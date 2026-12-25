#pragma once

#include <atomic>
#include <cstdint>
#include <memory>
#include <string>

#include "api/audio/audio_device_defines.h"
#include "modules/audio_device/include/audio_device.h"
#include "modules/audio_device/include/audio_device_default.h"

namespace livekit_ffi {

/// Tether: why nothing comes from the microphone, or out of the speakers.
enum class SoundTrouble {
  kNone = 0,
  /// Windows' privacy settings don't let this app have it.
  kRefused = 1,
  kNoDevice = 2,
  /// Another app has it to itself.
  kBusy = 3,
  kBroken = 4,
};

class SoundLine;

/// Tether: the microphone and speakers on Windows, in place of WebRTC's own
/// code for them.
///
/// That one can't open a device unless Windows runs it at one of six rates and
/// with few channels, and stays with the device a call began with, even when
/// it's gone. Here Windows converts from and to 48 kHz, so any device will do.
/// The chosen device is used whenever it's there, and the default one, as that
/// changes, whenever it isn't. When there's neither for a while, silence is
/// recorded, so that the sound's clock goes on and nobody hears the voice late
/// afterwards.
///
/// Calls play and record like any other app does, on the everyday devices:
/// Windows would turn other apps down for a "communications" one.
class WindowsAudioDevice : public webrtc::webrtc_impl::AudioDeviceModuleDefault<
                               webrtc::AudioDeviceModule> {
 public:
  WindowsAudioDevice();
  ~WindowsAudioDevice() override;

  /// A device by its id or its name, there or not; empty for the default.
  void ChoosePlayout(const std::string& device);
  void ChooseRecording(const std::string& device);

  SoundTrouble PlayoutTrouble() const;
  SoundTrouble RecordingTrouble() const;

  int32_t ActiveAudioLayer(AudioLayer* layer) const override;
  int32_t RegisterAudioCallback(webrtc::AudioTransport* transport) override;
  int32_t Terminate() override;

  int16_t PlayoutDevices() override;
  int16_t RecordingDevices() override;
  int32_t PlayoutDeviceName(uint16_t index,
                            char name[webrtc::kAdmMaxDeviceNameSize],
                            char guid[webrtc::kAdmMaxGuidSize]) override;
  int32_t RecordingDeviceName(uint16_t index,
                              char name[webrtc::kAdmMaxDeviceNameSize],
                              char guid[webrtc::kAdmMaxGuidSize]) override;
  int32_t SetPlayoutDevice(uint16_t index) override;
  int32_t SetPlayoutDevice(WindowsDeviceType device) override;
  int32_t SetRecordingDevice(uint16_t index) override;
  int32_t SetRecordingDevice(WindowsDeviceType device) override;

  int32_t PlayoutIsAvailable(bool* available) override;
  int32_t InitPlayout() override;
  bool PlayoutIsInitialized() const override;
  int32_t StartPlayout() override;
  int32_t StopPlayout() override;
  bool Playing() const override;

  int32_t RecordingIsAvailable(bool* available) override;
  int32_t InitRecording() override;
  bool RecordingIsInitialized() const override;
  int32_t StartRecording() override;
  int32_t StopRecording() override;
  bool Recording() const override;

  int32_t SpeakerVolumeIsAvailable(bool* available) override;
  int32_t MicrophoneVolumeIsAvailable(bool* available) override;
  int32_t SpeakerMuteIsAvailable(bool* available) override;
  int32_t MicrophoneMuteIsAvailable(bool* available) override;

  int32_t StereoPlayoutIsAvailable(bool* available) const override;
  int32_t StereoPlayout(bool* enabled) const override;
  int32_t StereoRecordingIsAvailable(bool* available) const override;
  int32_t StereoRecording(bool* enabled) const override;

  int32_t PlayoutDelay(uint16_t* delay_ms) const override;

 private:
  webrtc::AudioTransport* transport_ = nullptr;
  std::string chosen_playout_;
  std::string chosen_recording_;
  bool playout_ready_ = false;
  bool recording_ready_ = false;
  /// While playing and recording.
  std::shared_ptr<SoundLine> playout_;
  std::shared_ptr<SoundLine> recording_;
  /// How long it takes until what was handed to Windows is heard.
  std::shared_ptr<std::atomic<int>> playout_delay_ms_;
};

}  // namespace livekit_ffi
