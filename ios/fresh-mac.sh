#!/bin/bash
# setup.sh : runs ON THE MAC, sent there over SSH. Only does what's missing, so it can run again.
#   parts: awake xcode simulators tools rust repo (all of them if none is named)
set -uo pipefail
export PATH=/opt/homebrew/bin:$HOME/.cargo/bin:$PATH
parts=${*:-awake tools rust repo xcode simulators}
say() { echo "$(date +%T) $*"; }
has() { command -v "$1" > /dev/null 2>&1; }
want() { case " $parts " in *" $1 "*) return 0;; esac; return 1; }
sudo -n true 2> /dev/null || { say "sudo asks for a password here"; exit 1; }
say "$(sw_vers -productName) $(sw_vers -productVersion), $(sysctl -n machdep.cpu.brand_string), $(($(sysctl -n hw.memsize) >> 30)) GB, $(df -g / | awk 'NR==2 {print $4}') GB free"

if want awake; then
    # Never asleep, back by itself after a power cut, and somebody signed in, or no simulator runs.
    sudo pmset -a sleep 0 disksleep 0 displaysleep 15 womp 1 autorestart 1
    fdesetup status
    defaults read /Library/Preferences/com.apple.loginwindow autoLoginUser 2> /dev/null | sed 's/^/signs in by itself: /' || say "nobody is signed in by itself after a restart"
fi
if want tools; then
    has brew || NONINTERACTIVE=1 /bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)" 2>&1 | tail -3
    # What SSH finds without a login.
    grep -qs homebrew ~/.zshenv || echo 'export PATH=/opt/homebrew/bin:$HOME/.cargo/bin:$PATH' >> ~/.zshenv
    for tool in xcodegen livekit; do brew list "$tool" > /dev/null 2>&1 || brew install -q "$tool" 2>&1 | tail -1; done
    say "xcodegen $(xcodegen --version 2>/dev/null | head -1), $(livekit-server --version 2>/dev/null | head -1)"
fi
if want rust; then
    has rustup || curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal 2>&1 | tail -2
    rustup -q target add aarch64-apple-ios aarch64-apple-ios-sim; say "$(rustc --version)"
fi
if want repo; then
    [ -d ~/tether/.git ] || git clone -q https://github.com/5TN1rcZRS79VAEFuUCRB/tether.git ~/tether
    say "the project: $(git -C ~/tether log --oneline -1)"
fi
if want xcode; then
    xcode=$(ls -d /Applications/Xcode*.app 2> /dev/null | sort -V | tail -1)
    [ -n "$xcode" ] || { say "no Xcode yet: App Store, Xcode, Get"; exit 1; }
    sudo xcode-select -s "$xcode"; sudo xcodebuild -license accept; sudo xcodebuild -runFirstLaunch
    sudo DevToolsSecurity -enable > /dev/null; sudo dseditgroup -o edit -a "$USER" -t user _developer
    say "$(xcodebuild -version | paste -sd' ' -)"
fi
if want simulators; then
    # The newest, and the one before.
    xcrun simctl list runtimes | grep -q iOS || xcodebuild -downloadPlatform iOS 2>&1 | tail -1
    xcrun simctl list runtimes | grep -q "iOS 26" || xcodebuild -downloadPlatform iOS -buildVersion 26.5 2>&1 | tail -1
    xcrun simctl list runtimes | grep iOS
fi
say "that's all"
