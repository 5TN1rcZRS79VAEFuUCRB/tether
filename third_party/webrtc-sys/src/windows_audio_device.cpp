// Tether: see windows_audio_device.h.

#include "livekit/windows_audio_device.h"

#include <windows.h>

#include <audioclient.h>
#include <avrt.h>
#include <mmdeviceapi.h>
#include <propsys.h>
#include <wrl/client.h>

#include <algorithm>
#include <cmath>
#include <cstring>
#include <map>
#include <mutex>
#include <optional>
#include <thread>
#include <utility>
#include <vector>

#include "rtc_base/logging.h"

namespace livekit_ffi {

using Microsoft::WRL::ComPtr;

namespace {

constexpr int kRate = 48000;
/// WebRTC takes and gives 10 ms at a time.
constexpr UINT32 kFrames = kRate / 100;
constexpr int64_t kFrameTime = 10'000;  // in microseconds, as Now() is

/// The delays, when Windows says nonsense.
constexpr int kLongestDelay = 500;

const PROPERTYKEY kFriendlyName = {
    {0xa45c254e, 0xdf1c, 0x4efd, {0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0}},
    14};
const PROPERTYKEY kDeviceFormat = {
    {0xf19f064d, 0x082c, 0x4e27, {0xbc, 0x73, 0x68, 0x82, 0xa1, 0xbb, 0x8e, 0x4c}},
    0};

const GUID kPcm = {0x00000001, 0x0000, 0x0010, {0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}};

int64_t Now() {
  static const int64_t frequency = [] {
    LARGE_INTEGER frequency;
    QueryPerformanceFrequency(&frequency);
    return frequency.QuadPart;
  }();
  LARGE_INTEGER count;
  QueryPerformanceCounter(&count);
  return count.QuadPart / frequency * 1'000'000 +
         count.QuadPart % frequency * 1'000'000 / frequency;
}

std::string Hex(HRESULT result) {
  char text[16];
  snprintf(text, sizeof(text), "0x%08lx", static_cast<unsigned long>(result));
  return text;
}

std::string Narrow(const std::wstring& wide) {
  int size = WideCharToMultiByte(CP_UTF8, 0, wide.data(), static_cast<int>(wide.size()),
                                 nullptr, 0, nullptr, nullptr);
  std::string narrow(size, '\0');
  WideCharToMultiByte(CP_UTF8, 0, wide.data(), static_cast<int>(wide.size()),
                      narrow.data(), size, nullptr, nullptr);
  return narrow;
}

std::wstring Widen(const std::string& narrow) {
  int size = MultiByteToWideChar(CP_UTF8, 0, narrow.data(), static_cast<int>(narrow.size()),
                                 nullptr, 0);
  std::wstring wide(size, L'\0');
  MultiByteToWideChar(CP_UTF8, 0, narrow.data(), static_cast<int>(narrow.size()),
                      wide.data(), size);
  return wide;
}

/// COM, for as long as a thread needs it.
class Com {
 public:
  Com() : mine_(SUCCEEDED(CoInitializeEx(nullptr, COINIT_MULTITHREADED))) {}
  ~Com() {
    if (mine_) {
      CoUninitialize();
    }
  }
  Com(const Com&) = delete;
  Com& operator=(const Com&) = delete;

 private:
  const bool mine_;
};

class Event {
 public:
  explicit Event(bool stays = false)
      : handle_(CreateEventW(nullptr, stays, FALSE, nullptr)) {}
  ~Event() { CloseHandle(handle_); }
  Event(const Event&) = delete;
  Event& operator=(const Event&) = delete;

  void Set() const { SetEvent(handle_); }
  HANDLE handle() const { return handle_; }

 private:
  const HANDLE handle_;
};

std::wstring IdOf(IMMDevice* device) {
  LPWSTR text = nullptr;
  if (!device || FAILED(device->GetId(&text)) || !text) {
    return L"";
  }
  std::wstring id = text;
  CoTaskMemFree(text);
  return id;
}

std::wstring NameOf(IMMDevice* device) {
  ComPtr<IPropertyStore> properties;
  if (!device || FAILED(device->OpenPropertyStore(STGM_READ, &properties))) {
    return L"";
  }
  PROPVARIANT value;
  PropVariantInit(&value);
  std::wstring name;
  if (SUCCEEDED(properties->GetValue(kFriendlyName, &value)) && value.vt == VT_LPWSTR &&
      value.pwszVal) {
    name = value.pwszVal;
  }
  PropVariantClear(&value);
  return name;
}

ComPtr<IMMDeviceEnumerator> Enumerator() {
  ComPtr<IMMDeviceEnumerator> enumerator;
  HRESULT made = CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL,
                                  IID_PPV_ARGS(&enumerator));
  if (FAILED(made)) {
    RTC_LOG(LS_ERROR) << "sound: no list of devices, " << Hex(made);
  }
  return enumerator;
}

/// Those that are plugged in and switched on.
std::vector<ComPtr<IMMDevice>> Devices(IMMDeviceEnumerator* enumerator, EDataFlow flow) {
  std::vector<ComPtr<IMMDevice>> devices;
  ComPtr<IMMDeviceCollection> all;
  UINT count = 0;
  if (!enumerator ||
      FAILED(enumerator->EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE, &all)) ||
      FAILED(all->GetCount(&count))) {
    return devices;
  }
  for (UINT index = 0; index < count; index++) {
    ComPtr<IMMDevice> device;
    if (SUCCEEDED(all->Item(index, &device))) {
      devices.push_back(std::move(device));
    }
  }
  return devices;
}

/// Says when devices come, go or change, or another one becomes the default.
class Watcher final : public IMMNotificationClient {
 public:
  Watcher(EDataFlow flow, std::shared_ptr<Event> changed)
      : flow_(flow), changed_(std::move(changed)) {}

  ULONG STDMETHODCALLTYPE AddRef() override { return ++references_; }
  ULONG STDMETHODCALLTYPE Release() override {
    ULONG left = --references_;
    if (left == 0) {
      delete this;
    }
    return left;
  }
  HRESULT STDMETHODCALLTYPE QueryInterface(REFIID id, void** object) override {
    if (id != __uuidof(IUnknown) && id != __uuidof(IMMNotificationClient)) {
      *object = nullptr;
      return E_NOINTERFACE;
    }
    *object = static_cast<IMMNotificationClient*>(this);
    AddRef();
    return S_OK;
  }

  HRESULT STDMETHODCALLTYPE OnDeviceStateChanged(LPCWSTR, DWORD) override {
    changed_->Set();
    return S_OK;
  }
  HRESULT STDMETHODCALLTYPE OnDeviceAdded(LPCWSTR) override {
    changed_->Set();
    return S_OK;
  }
  HRESULT STDMETHODCALLTYPE OnDeviceRemoved(LPCWSTR) override {
    changed_->Set();
    return S_OK;
  }
  HRESULT STDMETHODCALLTYPE OnDefaultDeviceChanged(EDataFlow flow,
                                                   ERole role,
                                                   LPCWSTR) override {
    if (flow == flow_ && role == eConsole) {
      changed_->Set();
    }
    return S_OK;
  }
  HRESULT STDMETHODCALLTYPE OnPropertyValueChanged(LPCWSTR,
                                                   const PROPERTYKEY key) override {
    if (key.pid == kDeviceFormat.pid && IsEqualGUID(key.fmtid, kDeviceFormat.fmtid)) {
      changed_->Set();
    }
    return S_OK;
  }

 private:
  ~Watcher() = default;

  std::atomic<ULONG> references_{1};
  const EDataFlow flow_;
  const std::shared_ptr<Event> changed_;
};

/// A device that's open and running.
struct OpenDevice {
  std::wstring id;
  ComPtr<IAudioClient> client;
  ComPtr<IAudioCaptureClient> capture;
  ComPtr<IAudioRenderClient> render;
  ComPtr<IAudioClock> clock;
  UINT64 clock_rate = 1;
  UINT32 size = 0;
  /// As Windows gives and takes them.
  WORD channels = 2;
  /// Set by Windows whenever there's something to do.
  Event ready;
  /// Handed to it since it started.
  UINT64 played = 0;
  /// When it last took or gave sound.
  int64_t alive = 0;
};

}  // namespace

/// The microphone or the speakers, from start to stop. One thread handles the
/// sound and never waits for a device; another one finds the device to use,
/// opens it, and hands it over. That can take seconds with some.
class SoundLine : public std::enable_shared_from_this<SoundLine> {
 public:
  SoundLine(EDataFlow flow,
            webrtc::AudioTransport* transport,
            std::string chosen,
            std::shared_ptr<std::atomic<int>> playout_delay_ms)
      : flow_(flow),
        transport_(transport),
        playout_delay_ms_(std::move(playout_delay_ms)),
        chosen_(Widen(chosen)) {}

  void Start() {
    sound_ = std::thread([line = shared_from_this()] { line->Run(); });
    std::thread([line = shared_from_this()] { line->Keep(); }).detach();
  }

  /// No sound after this. A device that's still being opened isn't waited for.
  void Stop() {
    stopped_ = true;
    stop_.Set();
    sound_.join();
  }

  void Choose(const std::string& chosen) {
    {
      std::lock_guard<std::mutex> lock(mutex_);
      chosen_ = Widen(chosen);
    }
    changed_->Set();
  }

  SoundTrouble trouble() const { return trouble_; }

 private:
  const char* what() const { return flow_ == eCapture ? "microphone" : "speakers"; }

  // ---------------------------------------------------------------------------
  // The thread that finds and opens devices
  // ---------------------------------------------------------------------------

  void Keep() {
    SetThreadDescription(GetCurrentThread(), L"sound devices");
    Com com;
    ComPtr<IMMDeviceEnumerator> enumerator = Enumerator();
    ComPtr<Watcher> watcher;
    watcher.Attach(new Watcher(flow_, changed_));
    if (enumerator) {
      enumerator->RegisterEndpointNotificationCallback(watcher.Get());
    }
    HANDLE events[] = {stop_.handle(), changed_->handle()};
    while (!stopped_) {
      bool well = Look(enumerator.Get());
      // Windows tells of changes, but who knows if of all of them.
      DWORD woken = WaitForMultipleObjects(2, events, FALSE, well ? 2000 : 200);
      if (woken == WAIT_OBJECT_0 + 1) {
        RTC_LOG(LS_VERBOSE) << "sound: a change for the " << what();
        // Mostly there are several at once.
        WaitForSingleObject(stop_.handle(), 50);
        failed_.clear();
      }
      std::vector<std::unique_ptr<OpenDevice>> done;
      {
        std::lock_guard<std::mutex> lock(mutex_);
        done.swap(done_);
      }
    }
    if (enumerator) {
      enumerator->UnregisterEndpointNotificationCallback(watcher.Get());
    }
    std::lock_guard<std::mutex> lock(mutex_);
    next_.reset();
    done_.clear();
  }

  /// Opens the device that should be in use, unless it is. Whether all's well.
  bool Look(IMMDeviceEnumerator* enumerator) {
    std::wstring chosen, current, lost;
    {
      std::lock_guard<std::mutex> lock(mutex_);
      chosen = chosen_;
      current = current_;
      lost.swap(lost_);
    }
    if (!lost.empty()) {
      // It may only have got other settings, and be back in a moment.
      retry_ = lost;
      retry_until_ = Now() + 400'000;
    }
    std::vector<ComPtr<IMMDevice>> candidates;
    if (!chosen.empty()) {
      for (auto& device : Devices(enumerator, flow_)) {
        if (IdOf(device.Get()) == chosen || NameOf(device.Get()) == chosen) {
          candidates.push_back(device);
          break;
        }
      }
    }
    ComPtr<IMMDevice> usual;
    if (enumerator && SUCCEEDED(enumerator->GetDefaultAudioEndpoint(flow_, eConsole, &usual)) &&
        (candidates.empty() || IdOf(usual.Get()) != IdOf(candidates.front().Get()))) {
      candidates.push_back(usual);
    }

    HRESULT problem = S_OK;
    std::wstring failed;
    for (auto& device : candidates) {
      std::wstring id = IdOf(device.Get());
      auto before = failed_.find(id);
      if (id != current && before != failed_.end() && Now() < before->second.second) {
        problem = before->second.first;
        continue;
      }
      HRESULT result = id == current ? S_OK : Open(device.Get(), id);
      if (stopped_) {
        return true;
      }
      if (SUCCEEDED(result)) {
        if (!failed.empty()) {
          // There's another one for now, so that needn't be tried as often.
          failed_[failed].second = Now() + 10'000'000;
        }
        failed_.erase(id);
        trouble_ = SoundTrouble::kNone;
        return true;
      }
      if (id == retry_ && Now() < retry_until_) {
        return false;
      }
      if (before == failed_.end() || before->second.first != result) {
        RTC_LOG(LS_WARNING) << "sound: couldn't open the " << what() << " "
                            << Narrow(NameOf(device.Get())) << ", " << Hex(result);
      }
      problem = result;
      failed = id;
      // Again in a while, or as soon as something changes.
      failed_[id] = {result, Now() + 1'000'000};
    }
    if (!current.empty()) {
      // Better than none.
      return true;
    }
    trouble_ = candidates.empty() ? SoundTrouble::kNoDevice : Trouble(problem);
    return false;
  }

  static SoundTrouble Trouble(HRESULT problem) {
    switch (problem) {
      case E_ACCESSDENIED:
        return SoundTrouble::kRefused;
      case AUDCLNT_E_DEVICE_IN_USE:
      case AUDCLNT_E_EXCLUSIVE_MODE_ONLY:
        return SoundTrouble::kBusy;
      default:
        return SoundTrouble::kBroken;
    }
  }

  HRESULT Open(IMMDevice* device, const std::wstring& id) {
    auto open = std::make_unique<OpenDevice>();
    open->id = id;
    HRESULT result = device->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr,
                                      reinterpret_cast<void**>(open->client.GetAddressOf()));
    if (FAILED(result)) {
      return result;
    }
    WAVEFORMATEX* own = nullptr;
    result = open->client->GetMixFormat(&own);
    if (FAILED(result)) {
      return result;
    }
    const DWORD own_rate = own->nSamplesPerSec;
    const WORD own_channels = std::max<WORD>(own->nChannels, 1);
    DWORD places = 0;
    if (own->wFormatTag == WAVE_FORMAT_EXTENSIBLE && own->cbSize >= 22) {
      places = reinterpret_cast<WAVEFORMATEXTENSIBLE*>(own)->dwChannelMask;
    }
    CoTaskMemFree(own);
    // Always played in stereo. Recorded as it is: Windows makes a voice in one
    // or two of many channels a lot quieter if it's asked for only two.
    open->channels = flow_ == eCapture ? own_channels : 2;

    WAVEFORMATEXTENSIBLE extensible = {};
    WAVEFORMATEX& format = extensible.Format;
    format.wFormatTag = WAVE_FORMAT_PCM;
    format.nChannels = open->channels;
    format.nSamplesPerSec = kRate;
    format.wBitsPerSample = 16;
    format.nBlockAlign = format.nChannels * format.wBitsPerSample / 8;
    format.nAvgBytesPerSec = format.nSamplesPerSec * format.nBlockAlign;
    if (open->channels > 2) {
      format.wFormatTag = WAVE_FORMAT_EXTENSIBLE;
      format.cbSize = sizeof(extensible) - sizeof(format);
      extensible.Samples.wValidBitsPerSample = format.wBitsPerSample;
      extensible.dwChannelMask = places;
      extensible.SubFormat = kPcm;
    }
    // As much as a busy computer may be late to fetch from a microphone. It
    // adds no delay: what's there is fetched at once. For the speakers as
    // little as goes.
    const REFERENCE_TIME size = flow_ == eCapture ? 2'000'000 : 200'000;
    DWORD flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM |
                  AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    if (flow_ == eCapture) {
      // As before: for the speakers, Windows remembers the app's volume.
      flags |= AUDCLNT_STREAMFLAGS_NOPERSIST;
    }
    result = open->client->Initialize(AUDCLNT_SHAREMODE_SHARED, flags, size, 0, &format, nullptr);
    if (FAILED(result)) {
      return result;
    }
    if (FAILED(result = open->client->GetBufferSize(&open->size)) ||
        FAILED(result = open->client->SetEventHandle(open->ready.handle()))) {
      return result;
    }
    if (flow_ == eCapture) {
      result = open->client->GetService(IID_PPV_ARGS(&open->capture));
    } else {
      result = open->client->GetService(IID_PPV_ARGS(&open->render));
      if (SUCCEEDED(open->client->GetService(IID_PPV_ARGS(&open->clock))) &&
          (FAILED(open->clock->GetFrequency(&open->clock_rate)) || open->clock_rate == 0)) {
        open->clock.Reset();
      }
      BYTE* silence = nullptr;
      if (SUCCEEDED(result) &&
          SUCCEEDED(result = open->render->GetBuffer(open->size, &silence))) {
        result = open->render->ReleaseBuffer(open->size, AUDCLNT_BUFFERFLAGS_SILENT);
        open->played = open->size;
      }
    }
    if (FAILED(result) || FAILED(result = open->client->Start())) {
      return result;
    }
    open->alive = Now();
    RTC_LOG(LS_INFO) << "sound: the " << what() << " " << Narrow(NameOf(device)) << ", "
                     << own_channels << " channels at " << own_rate << " Hz, "
                     << open->size * 1000 / kRate << " ms";
    std::lock_guard<std::mutex> lock(mutex_);
    if (stopped_) {
      return S_OK;
    }
    current_ = id;
    if (next_) {
      done_.push_back(std::move(next_));
    }
    next_ = std::move(open);
    handed_.Set();
    return S_OK;
  }

  // ---------------------------------------------------------------------------
  // The thread with the sound
  // ---------------------------------------------------------------------------

  void Run() {
    SetThreadDescription(GetCurrentThread(),
                         flow_ == eCapture ? L"microphone" : L"speakers");
    Com com;
    DWORD task = 0;
    HANDLE priority = AvSetMmThreadCharacteristicsW(L"Pro Audio", &task);
    if (priority) {
      AvSetMmThreadPriority(priority, AVRT_PRIORITY_CRITICAL);
    } else {
      SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
    }

    std::unique_ptr<OpenDevice> device;
    due_ = Now();
    while (true) {
      HANDLE events[] = {stop_.handle(), handed_.handle(),
                         device ? device->ready.handle() : nullptr};
      DWORD woken = WaitForMultipleObjects(device ? 3 : 2, events, FALSE, device ? 50 : 5);
      if (woken == WAIT_OBJECT_0) {
        break;
      }
      if (woken == WAIT_OBJECT_0 + 1) {
        std::lock_guard<std::mutex> lock(mutex_);
        if (next_) {
          if (device) {
            device->client->Stop();
            done_.push_back(std::move(device));
          }
          device = std::move(next_);
          recorded_.clear();
          loudness_.clear();
          picked_ = 0;
        }
      }
      if (device) {
        HRESULT result = flow_ == eCapture ? Record(*device) : Play(*device);
        // Some that are gone don't say so.
        if (SUCCEEDED(result) && Now() - device->alive > 3'000'000) {
          result = AUDCLNT_E_DEVICE_INVALIDATED;
        }
        if (FAILED(result)) {
          RTC_LOG(LS_WARNING) << "sound: lost the " << what() << ", " << Hex(result);
          device->client->Stop();
          recorded_.clear();
          std::lock_guard<std::mutex> lock(mutex_);
          if (current_ == device->id && !next_) {
            lost_ = current_;
            current_.clear();
          }
          done_.push_back(std::move(device));
          changed_->Set();
        }
      }
      KeepPace(device != nullptr);
    }
    if (device) {
      device->client->Stop();
      device.reset();
    }
    if (priority) {
      AvRevertMmThreadCharacteristics(priority);
    }
  }

  /// Without a device, or with one that's stuck, the clock says when it's time
  /// for the next 10 ms.
  void KeepPace(bool device) {
    int64_t now = Now();
    if (now < due_ + (device ? 100'000 : 0)) {
      return;
    }
    // Not all of it after the computer slept.
    due_ = std::max(due_, now - 1'000'000);
    for (; due_ <= now; due_ += kFrameTime) {
      if (flow_ == eCapture) {
        if (!recorded_any_) {
          continue;
        }
        std::memset(frame_, 0, sizeof(frame_));
        Deliver(0);
      } else {
        Fetch();
        *playout_delay_ms_ = 0;
      }
    }
  }

  void Deliver(int delay_ms) {
    if (!transport_) {
      return;
    }
    uint32_t level = 0;
    transport_->RecordedDataIsAvailable(frame_, kFrames, channels_ * sizeof(int16_t), channels_,
                                        kRate, *playout_delay_ms_ + delay_ms, 0, 0, false, level,
                                        std::nullopt);
  }

  void Fetch() {
    std::memset(frame_, 0, sizeof(frame_));
    if (!transport_) {
      return;
    }
    size_t samples = 0;
    int64_t elapsed_ms = -1;
    int64_t ntp_ms = -1;
    if (transport_->NeedMorePlayData(kFrames, 2 * sizeof(int16_t), 2, kRate, frame_, samples,
                                     &elapsed_ms, &ntp_ms) != 0) {
      std::memset(frame_, 0, sizeof(frame_));
    }
  }

  HRESULT Record(OpenDevice& device) {
    while (true) {
      BYTE* data = nullptr;
      UINT32 frames = 0;
      DWORD flags = 0;
      UINT64 time = 0;
      HRESULT result = device.capture->GetBuffer(&data, &frames, &flags, nullptr, &time);
      if (FAILED(result) || result == AUDCLNT_S_BUFFER_EMPTY || frames == 0) {
        return result;
      }
      const size_t before = recorded_.size() / device.channels;
      recorded_.resize((before + frames) * device.channels);
      int16_t* to = recorded_.data() + before * device.channels;
      if (flags & AUDCLNT_BUFFERFLAGS_SILENT) {
        std::memset(to, 0, frames * device.channels * sizeof(int16_t));
      } else {
        std::memcpy(to, data, frames * device.channels * sizeof(int16_t));
      }
      if (FAILED(result = device.capture->ReleaseBuffer(frames))) {
        return result;
      }
      const int64_t now = Now();
      device.alive = now;
      channels_ = std::min<size_t>(device.channels, 2);
      recorded_any_ = true;
      // How long ago the oldest of it was heard.
      if (!(flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR)) {
        recording_delay_ms_ = static_cast<int>((now - static_cast<int64_t>(time / 10)) / 1000);
      }
      int64_t delay = recording_delay_ms_ + static_cast<int64_t>(before) * 1000 / kRate;
      size_t done = 0;
      for (; before + frames - done >= kFrames; done += kFrames, delay -= 10) {
        const int16_t* from = recorded_.data() + done * device.channels;
        if (device.channels <= 2) {
          std::memcpy(frame_, from, kFrames * device.channels * sizeof(int16_t));
        } else {
          PickChannels(from, device.channels);
        }
        Deliver(static_cast<int>(std::clamp<int64_t>(delay, 0, kLongestDelay)));
      }
      recorded_.erase(recorded_.begin(), recorded_.begin() + done * device.channels);
      due_ = Now() + kFrameTime;
    }
  }

  /// Two of a device's many channels: the first ones, unless the voice is
  /// elsewhere, as with something that has several sockets for microphones.
  void PickChannels(const int16_t* from, size_t channels) {
    loudness_.resize(channels);
    for (size_t channel = 0; channel < channels; channel++) {
      float sum = 0;
      for (size_t frame = 0; frame < kFrames; frame++) {
        const float sample = from[frame * channels + channel] / 32768.f;
        sum += sample * sample;
      }
      // Over about a second.
      loudness_[channel] += (sum / kFrames - loudness_[channel]) * 0.01f;
    }
    const size_t loudest =
        std::max_element(loudness_.begin(), loudness_.end()) - loudness_.begin();
    auto other = [&](size_t channel) { return (channel ^ 1) < channels ? channel ^ 1 : channel; };
    picked_ = picked_ < channels ? picked_ : 0;
    // 20 dB louder than where we are, and not just hiss.
    if (loudness_[loudest] > 1e-5f &&
        loudness_[loudest] > 100 * std::max(loudness_[picked_], loudness_[other(picked_)])) {
      picked_ = loudest & ~size_t{1};
    }
    const size_t left = picked_;
    const size_t right = other(picked_);
    for (size_t frame = 0; frame < kFrames; frame++) {
      frame_[frame * 2] = from[frame * channels + left];
      frame_[frame * 2 + 1] = from[frame * channels + right];
    }
  }

  HRESULT Play(OpenDevice& device) {
    UINT32 waiting = 0;
    HRESULT result = device.client->GetCurrentPadding(&waiting);
    if (FAILED(result)) {
      return result;
    }
    for (UINT32 room = device.size - std::min(waiting, device.size); room >= kFrames;
         room -= kFrames) {
      Fetch();
      BYTE* to = nullptr;
      if (FAILED(result = device.render->GetBuffer(kFrames, &to))) {
        return result;
      }
      std::memcpy(to, frame_, sizeof(frame_));
      if (FAILED(result = device.render->ReleaseBuffer(kFrames, 0))) {
        return result;
      }
      device.played += kFrames;
      device.alive = Now();
      due_ = device.alive + kFrameTime;
    }
    UINT64 heard = 0;
    if (device.clock && SUCCEEDED(device.clock->GetPosition(&heard, nullptr))) {
      double left = static_cast<double>(device.played) / kRate -
                    static_cast<double>(heard) / device.clock_rate;
      *playout_delay_ms_ = std::clamp(static_cast<int>(std::lround(left * 1000)), 0, kLongestDelay);
    }
    return S_OK;
  }

  const EDataFlow flow_;
  webrtc::AudioTransport* const transport_;
  const std::shared_ptr<std::atomic<int>> playout_delay_ms_;

  std::thread sound_;
  Event stop_{true};
  std::atomic<bool> stopped_{false};
  /// Which device to use has to be looked at again.
  const std::shared_ptr<Event> changed_ = std::make_shared<Event>();
  /// There's a next_.
  Event handed_;
  std::atomic<SoundTrouble> trouble_{SoundTrouble::kNone};

  std::mutex mutex_;
  // Under the mutex: the chosen device's id or name, the id of the one in use,
  // the one that was until it failed, the one to use next, and those to close.
  std::wstring chosen_;
  std::wstring current_;
  std::wstring lost_;
  std::unique_ptr<OpenDevice> next_;
  std::vector<std::unique_ptr<OpenDevice>> done_;

  // For the thread that opens devices: which couldn't be opened, why, and when
  // to try again.
  std::map<std::wstring, std::pair<HRESULT, int64_t>> failed_;
  std::wstring retry_;
  int64_t retry_until_ = 0;

  // For the thread with the sound.
  int16_t frame_[kFrames * 2] = {};
  /// Not yet 10 ms.
  std::vector<int16_t> recorded_;
  /// Before there's anything, there's nothing to go on with.
  bool recorded_any_ = false;
  size_t channels_ = 1;
  int recording_delay_ms_ = 0;
  /// With more than two channels: how loud each is, and the first of the two.
  std::vector<float> loudness_;
  size_t picked_ = 0;
  /// When the next 10 ms are.
  int64_t due_ = 0;
};

WindowsAudioDevice::WindowsAudioDevice()
    : playout_delay_ms_(std::make_shared<std::atomic<int>>(0)) {}

WindowsAudioDevice::~WindowsAudioDevice() {
  Terminate();
}

void WindowsAudioDevice::ChoosePlayout(const std::string& device) {
  chosen_playout_ = device;
  if (playout_) {
    playout_->Choose(device);
  }
}

void WindowsAudioDevice::ChooseRecording(const std::string& device) {
  chosen_recording_ = device;
  if (recording_) {
    recording_->Choose(device);
  }
}

SoundTrouble WindowsAudioDevice::PlayoutTrouble() const {
  return playout_ ? playout_->trouble() : SoundTrouble::kNone;
}

SoundTrouble WindowsAudioDevice::RecordingTrouble() const {
  return recording_ ? recording_->trouble() : SoundTrouble::kNone;
}

int32_t WindowsAudioDevice::ActiveAudioLayer(AudioLayer* layer) const {
  *layer = kWindowsCoreAudio2;
  return 0;
}

int32_t WindowsAudioDevice::RegisterAudioCallback(webrtc::AudioTransport* transport) {
  if (transport != transport_) {
    StopPlayout();
    StopRecording();
    transport_ = transport;
  }
  return 0;
}

int32_t WindowsAudioDevice::Terminate() {
  StopPlayout();
  StopRecording();
  return 0;
}

static int16_t DeviceCount(EDataFlow flow) {
  Com com;
  return static_cast<int16_t>(Devices(Enumerator().Get(), flow).size());
}

static int32_t DeviceName(EDataFlow flow, uint16_t index, char* name, char* guid) {
  Com com;
  auto devices = Devices(Enumerator().Get(), flow);
  if (index >= devices.size()) {
    return -1;
  }
  if (name) {
    snprintf(name, webrtc::kAdmMaxDeviceNameSize, "%s",
             Narrow(NameOf(devices[index].Get())).c_str());
  }
  if (guid) {
    snprintf(guid, webrtc::kAdmMaxGuidSize, "%s", Narrow(IdOf(devices[index].Get())).c_str());
  }
  return 0;
}

int16_t WindowsAudioDevice::PlayoutDevices() {
  return DeviceCount(eRender);
}

int16_t WindowsAudioDevice::RecordingDevices() {
  return DeviceCount(eCapture);
}

int32_t WindowsAudioDevice::PlayoutDeviceName(uint16_t index,
                                              char name[webrtc::kAdmMaxDeviceNameSize],
                                              char guid[webrtc::kAdmMaxGuidSize]) {
  return DeviceName(eRender, index, name, guid);
}

int32_t WindowsAudioDevice::RecordingDeviceName(uint16_t index,
                                                char name[webrtc::kAdmMaxDeviceNameSize],
                                                char guid[webrtc::kAdmMaxGuidSize]) {
  return DeviceName(eCapture, index, name, guid);
}

int32_t WindowsAudioDevice::SetPlayoutDevice(uint16_t index) {
  char id[webrtc::kAdmMaxGuidSize] = {0};
  if (DeviceName(eRender, index, nullptr, id) != 0) {
    return -1;
  }
  ChoosePlayout(id);
  return 0;
}

int32_t WindowsAudioDevice::SetPlayoutDevice(WindowsDeviceType) {
  ChoosePlayout("");
  return 0;
}

int32_t WindowsAudioDevice::SetRecordingDevice(uint16_t index) {
  char id[webrtc::kAdmMaxGuidSize] = {0};
  if (DeviceName(eCapture, index, nullptr, id) != 0) {
    return -1;
  }
  ChooseRecording(id);
  return 0;
}

int32_t WindowsAudioDevice::SetRecordingDevice(WindowsDeviceType) {
  ChooseRecording("");
  return 0;
}

// Always: a device may yet come.
int32_t WindowsAudioDevice::PlayoutIsAvailable(bool* available) {
  *available = true;
  return 0;
}

int32_t WindowsAudioDevice::InitPlayout() {
  playout_ready_ = true;
  return 0;
}

bool WindowsAudioDevice::PlayoutIsInitialized() const {
  return playout_ready_;
}

int32_t WindowsAudioDevice::StartPlayout() {
  if (!playout_ready_) {
    return -1;
  }
  if (!playout_) {
    playout_ = std::make_shared<SoundLine>(eRender, transport_, chosen_playout_, playout_delay_ms_);
    playout_->Start();
  }
  return 0;
}

int32_t WindowsAudioDevice::StopPlayout() {
  if (playout_) {
    playout_->Stop();
    playout_.reset();
  }
  playout_ready_ = false;
  *playout_delay_ms_ = 0;
  return 0;
}

bool WindowsAudioDevice::Playing() const {
  return playout_ != nullptr;
}

int32_t WindowsAudioDevice::RecordingIsAvailable(bool* available) {
  *available = true;
  return 0;
}

int32_t WindowsAudioDevice::InitRecording() {
  recording_ready_ = true;
  return 0;
}

bool WindowsAudioDevice::RecordingIsInitialized() const {
  return recording_ready_;
}

int32_t WindowsAudioDevice::StartRecording() {
  if (!recording_ready_) {
    return -1;
  }
  if (!recording_) {
    recording_ =
        std::make_shared<SoundLine>(eCapture, transport_, chosen_recording_, playout_delay_ms_);
    recording_->Start();
  }
  return 0;
}

int32_t WindowsAudioDevice::StopRecording() {
  if (recording_) {
    recording_->Stop();
    recording_.reset();
  }
  recording_ready_ = false;
  return 0;
}

bool WindowsAudioDevice::Recording() const {
  return recording_ != nullptr;
}

int32_t WindowsAudioDevice::SpeakerVolumeIsAvailable(bool* available) {
  *available = false;
  return 0;
}

int32_t WindowsAudioDevice::MicrophoneVolumeIsAvailable(bool* available) {
  *available = false;
  return 0;
}

int32_t WindowsAudioDevice::SpeakerMuteIsAvailable(bool* available) {
  *available = false;
  return 0;
}

int32_t WindowsAudioDevice::MicrophoneMuteIsAvailable(bool* available) {
  *available = false;
  return 0;
}

int32_t WindowsAudioDevice::StereoPlayoutIsAvailable(bool* available) const {
  *available = true;
  return 0;
}

int32_t WindowsAudioDevice::StereoPlayout(bool* enabled) const {
  *enabled = true;
  return 0;
}

int32_t WindowsAudioDevice::StereoRecordingIsAvailable(bool* available) const {
  *available = true;
  return 0;
}

int32_t WindowsAudioDevice::StereoRecording(bool* enabled) const {
  *enabled = true;
  return 0;
}

int32_t WindowsAudioDevice::PlayoutDelay(uint16_t* delay_ms) const {
  *delay_ms = static_cast<uint16_t>(playout_delay_ms_->load());
  return 0;
}

}  // namespace livekit_ffi
