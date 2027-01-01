import SwiftUI

@MainActor
extension Stage {
    /// What runs between the pictures that fill the display, on that ground, and their corners.
    func drawBetween(_ context: GraphicsContext, ground: Color) {
        for pane in panes where painted(pane) { drawCorners(context, pane.pose, ground) }
        for wire in between() { draw(context, wire, 5) }
        for knot in knots where knot.there > 0 {
            var context = context
            context.opacity = knot.there
            Cord.of(8).tie(context, at: knot.at, angle: knot.upright ? 0 : .pi / 2, colour: knot.by.hue.line, ground: ground)
        }
    }

    /// What ties the small ones together.
    func drawSmall(_ context: GraphicsContext, ground: Color) {
        let cord = Cord.of(3.6)
        let wires = small()
        for wire in wires { draw(context, wire, cord.thick) }
        for wire in wires where wire.there > 0 {
            guard let leaves = wire.colours.first, let comes = wire.colours.last else { continue }
            let inside = wire.side * (cord.thick / 2)
            // To the edge it goes wherever that is.
            let angle = (wire.edge ? wire.to - wire.from : wire.side).degrees * .pi / 180
            var context = context
            context.opacity = wire.there
            cord.tie(context, at: wire.from - inside, angle: angle, colour: leaves.color, ground: ground)
            if !wire.edge { cord.tie(context, at: wire.to + inside, angle: angle, colour: comes.color, ground: ground) }
        }
    }

    /// Round those without a picture that moves, while they talk.
    func drawShine(_ context: GraphicsContext) {
        for pane in panes + left {
            guard let (out, there) = shine(pane) else { continue }
            let (place, round) = (pane.pose.place, pane.pose.cut[0])
            let (middle, tilt) = (Spot(place.midX, place.midY), Hue.tilt(Spot(place.width, place.height)))
            // Not over them, while they're on their way: they aren't always in front of it.
            var path = Path(roundedRect: place.insetBy(dx: -out, dy: -out), cornerRadius: round + out, style: .circular)
            path.addPath(Path(roundedRect: place.insetBy(dx: 1, dy: 1), cornerRadius: max(round - 1, 0), style: .circular))
            var context = context
            context.opacity = there
            context.fill(
                path, with: .linearGradient(pane.hue.both, startPoint: (middle - tilt).point, endPoint: (middle + tilt).point),
                style: FillStyle(eoFill: true)
            )
        }
    }

    private func draw(_ context: GraphicsContext, _ wire: Wire, _ thick: Double) {
        guard wire.there > 0 else { return }
        var path = Path()
        path.move(to: wire.from.point)
        if wire.shakes {
            let count = Int(min(max((wire.to - wire.from).long / 3, 16), 170))
            for step in 1...count { path.addLine(to: wire.point(Double(step) / Double(count)).point) }
        } else {
            path.addQuadCurve(to: wire.to.point, control: ((wire.from + wire.to) / 2 + wire.sag * 2).point)
        }
        var context = context
        context.opacity = wire.there
        context.stroke(
            path, with: .linearGradient(Gradient(colors: wire.colours.map(\.color)), startPoint: wire.from.point, endPoint: wire.to.point),
            style: StrokeStyle(lineWidth: thick, lineCap: .round, lineJoin: .round)
        )
    }

    /// What's beside the bow, in the colour of the ground. Those of a small one aren't drawn: it's cut out.
    private func drawCorners(_ context: GraphicsContext, _ pose: Pose, _ ground: Color) {
        let place = pose.place
        func corner(_ round: Double, _ x: Double, _ y: Double, _ across: Double, _ down: Double) {
            if round < 0.5 { return }
            var path = Path()
            // A little further out than the picture goes.
            path.move(to: CGPoint(x: x - across, y: y - down))
            path.addLine(to: CGPoint(x: x + across * round, y: y - down))
            path.addLine(to: CGPoint(x: x + across * round, y: y))
            path.addArc(tangent1End: CGPoint(x: x, y: y), tangent2End: CGPoint(x: x, y: y + down * round), radius: round)
            path.addLine(to: CGPoint(x: x - across, y: y + down * round))
            path.closeSubpath()
            var context = context
            context.opacity = pose.there
            context.fill(path, with: .color(ground))
        }
        corner(pose.corners[0], place.minX, place.minY, 1, 1)
        corner(pose.corners[1], place.maxX, place.minY, -1, 1)
        corner(pose.corners[2], place.maxX, place.maxY, -1, -1)
        corner(pose.corners[3], place.minX, place.maxY, 1, -1)
    }
}
