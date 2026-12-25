import AVFoundation

/// Makes videos that are too big to send smaller, but as good as fits:
/// upright, at 30 frames a second at most, and in the colours every screen
/// shows right (others show what iPhones film in HDR far too pale).
enum Film {
    /// Encoders take what they're told only roughly, so it aims below `most`,
    /// and lower again if that wasn't enough.
    static func shrink(_ from: URL, into: URL, most: Int = Outgoing.most, progress: @escaping (Double) -> Void) async throws {
        let asset = AVURLAsset(url: from)
        guard let track = try? await asset.loadTracks(withMediaType: .video).first else {
            try Task.checkCancellation()
            throw Outgoing.Failure.tooBig
        }
        // The first is the ordinary one: newer iPhones add one with sound from all around.
        let sound = try await asset.loadTracks(withMediaType: .audio).first
        let length = try await asset.load(.duration)
        let (size, turn, rate) = try await track.load(.naturalSize, .preferredTransform, .nominalFrameRate)
        let shown = CGRect(origin: .zero, size: size).applying(turn)
        let (width, height) = (Double(shown.width), Double(shown.height))
        guard length.seconds > 0, width > 0, height > 0 else { throw Outgoing.Failure.tooBig }

        let short = min(width, height)
        /// What looks good with a short side of that: 8 Mbit/s for full HD.
        func good(_ side: Double) -> Double { side * side * max(width, height) / short * 3.9 }
        var bits = Double(most) * 0.92 * 8 / length.seconds - (sound == nil ? 0 : Double(soundBits))
        // As sharp as that many bits allow, and no sharper than it was.
        let sides: [Double] = [1080, 720, 540, 360, 240, 180]
        let decent = min(short, 360)
        guard bits >= good(decent) / 6 else {
            throw Outgoing.Failure(errorDescription: "That video is too long to send (100 MB at most).")
        }
        var side = sides.first { $0 <= short && $0 >= decent && bits >= good($0) / 2 } ?? decent
        var last = Int.max
        for _ in 0..<5 {
            bits = min(bits, good(side))
            let scale = side / short
            // Moved to where it starts at the corner, then as small as it gets.
            let place = turn
                .concatenating(CGAffineTransform(translationX: -shown.minX, y: -shown.minY))
                .concatenating(CGAffineTransform(scaleX: scale, y: scale))
            let picture = AVMutableVideoComposition()
            // Encoders want even numbers.
            picture.renderSize = CGSize(width: (width * scale / 2).rounded() * 2, height: (height * scale / 2).rounded() * 2)
            picture.frameDuration = CMTime(value: 1000, timescale: CMTimeScale((rate > 0 ? min(rate, 30) : 30) * 1000))
            picture.colorPrimaries = AVVideoColorPrimaries_ITU_R_709_2
            picture.colorTransferFunction = AVVideoTransferFunction_ITU_R_709_2
            picture.colorYCbCrMatrix = AVVideoYCbCrMatrix_ITU_R_709_2
            let layer = AVMutableVideoCompositionLayerInstruction(assetTrack: track)
            layer.setTransform(place, at: .zero)
            let whole = AVMutableVideoCompositionInstruction()
            whole.timeRange = CMTimeRange(start: .zero, duration: length)
            whole.layerInstructions = [layer]
            picture.instructions = [whole]

            try? FileManager.default.removeItem(at: into)
            try await write(asset, track, picture, Int(bits), sound, into: into) { progress($0 / length.seconds) }
            let got = try FileManager.default.size(of: into)
            if got <= most { return }
            // Some won't go below a quality they think decent: fewer pixels then.
            let fewer = sides.first { $0 < side }, stuck = Double(got) > Double(last) * 0.97
            if stuck, fewer == nil { break }
            last = got
            bits *= Double(most) * 0.9 / Double(got)
            if stuck || Double(got) > Double(most) * 1.1, let fewer { side = fewer }
        }
        throw Outgoing.Failure.tooBig
    }

    private static let soundBits = 128_000

    private static func write(
        _ asset: AVAsset, _ track: AVAssetTrack, _ picture: AVVideoComposition, _ bits: Int, _ sound: AVAssetTrack?,
        into: URL, progress: @escaping (Double) -> Void
    ) async throws {
        let reader = try AVAssetReader(asset: asset)
        let writer = try AVAssetWriter(outputURL: into, fileType: .mp4)
        // So it can start playing before all of it is there.
        writer.shouldOptimizeForNetworkUse = true

        let frames = AVAssetReaderVideoCompositionOutput(
            videoTracks: [track],
            videoSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange]
        )
        frames.videoComposition = picture
        var pairs: [(AVAssetReaderOutput, AVAssetWriterInput)] = [(frames, AVAssetWriterInput(mediaType: .video, outputSettings: [
            AVVideoCodecKey: AVVideoCodecType.h264,
            AVVideoWidthKey: Int(picture.renderSize.width),
            AVVideoHeightKey: Int(picture.renderSize.height),
            AVVideoCompressionPropertiesKey: [
                AVVideoAverageBitRateKey: bits,
                AVVideoProfileLevelKey: AVVideoProfileLevelH264HighAutoLevel,
                AVVideoMaxKeyFrameIntervalDurationKey: 2,
            ] as [String: Any],
        ]))]
        if let sound {
            let output = AVAssetReaderTrackOutput(track: sound, outputSettings: [
                AVFormatIDKey: kAudioFormatLinearPCM,
                AVSampleRateKey: 48_000,
                AVNumberOfChannelsKey: 2,
            ])
            pairs.append((output, AVAssetWriterInput(mediaType: .audio, outputSettings: [
                AVFormatIDKey: kAudioFormatMPEG4AAC,
                AVSampleRateKey: 48_000,
                AVNumberOfChannelsKey: 2,
                AVEncoderBitRateKey: soundBits,
            ])))
        }
        for (output, input) in pairs {
            output.alwaysCopiesSampleData = false
            input.expectsMediaDataInRealTime = false
            guard reader.canAdd(output), writer.canAdd(input) else { throw Outgoing.Failure.unreadable }
            reader.add(output)
            writer.add(input)
        }
        guard reader.startReading() else { throw reader.error ?? Outgoing.Failure.unreadable }
        guard writer.startWriting() else { throw writer.error ?? Outgoing.Failure.unreadable }
        writer.startSession(atSourceTime: .zero)

        // Sound and picture side by side: the writer waits for whichever is behind.
        await withTaskGroup(of: Void.self) { group in
            for (output, input) in pairs {
                group.addTask {
                    var told = -1.0
                    while writer.status == .writing, !Task.isCancelled {
                        guard input.isReadyForMoreMediaData else {
                            try? await Task.sleep(for: .milliseconds(5))
                            continue
                        }
                        guard let sample = output.copyNextSampleBuffer(), input.append(sample) else { break }
                        let at = sample.presentationTimeStamp.seconds
                        if input.mediaType == .video, at >= told + 0.5 {
                            told = at
                            progress(at)
                        }
                    }
                    input.markAsFinished()
                }
            }
        }
        if Task.isCancelled || reader.status == .failed || writer.status == .failed {
            let error = writer.error ?? reader.error
            reader.cancelReading()
            writer.cancelWriting()
            try Task.checkCancellation()
            throw error ?? Outgoing.Failure.unreadable
        }
        await writer.finishWriting()
        guard writer.status == .completed else { throw writer.error ?? Outgoing.Failure.unreadable }
    }
}

extension FileManager {
    func size(of file: URL) throws -> Int {
        (try attributesOfItem(atPath: file.path(percentEncoded: false))[.size] as? Int) ?? 0
    }
}
