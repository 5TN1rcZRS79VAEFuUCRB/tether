import SwiftUI

@MainActor
extension Stage {
    /// What runs between the pictures that fill the display, on that ground. Their corners are round where they aren't
    /// at its edge.
    func drawBetween(_ context: GraphicsContext, _ size: CGSize, ground: Color) {
        for pane in panes where pane.kind == .filling { drawCorners(context, pane, size, ground) }
        guard come > 0 else { return }
        for wire in between() { draw(context, wire, 5) }
        var context = context
        context.opacity = come
        for knot in knots {
            Cord.of(8).tie(context, at: knot.at, angle: knot.upright ? 0 : .pi / 2, colour: knot.by.hue.line, ground: ground)
        }
    }

    /// What ties the small ones together.
    func drawSmall(_ context: GraphicsContext, ground: Color) {
        let cord = Cord.of(3.6)
        let wires = small()
        for wire in wires { draw(context, wire, cord.thick) }
        for (at, wire) in wires.enumerated() {
            let way = wire.to - wire.from
            let last = at == wires.count - 1
            // The last one goes wherever the edge is. Between two of them it's as good as level.
            let angle = last ? atan2(way.y, way.x) : 0
            let inside = Spot(way.x > 0 ? cord.thick / 2 : -cord.thick / 2, 0)
            var context = context
            context.opacity = wire.there
            guard let leaves = wire.colours.first, let comes = wire.colours.last else { continue }
            cord.tie(context, at: wire.from - inside, angle: angle, colour: leaves.color, ground: ground)
            if !last { cord.tie(context, at: wire.to + inside, angle: angle, colour: comes.color, ground: ground) }
        }
    }

    /// Behind those without a picture that moves, while they talk.
    func drawShine(_ context: GraphicsContext) {
        for pane in panes where pane.kind == .round {
            let out = loud(pane) * 7
            guard out > 0.14 else { continue }
            let (middle, tilt) = (Spot(pane.place.midX, pane.place.midY), Hue.tilt(Spot(pane.place.width, pane.place.height)))
            var context = context
            context.opacity = 0.28
            context.fill(
                Path(ellipseIn: pane.place.insetBy(dx: -out, dy: -out)),
                with: .linearGradient(pane.hue.both, startPoint: (middle - tilt).point, endPoint: (middle + tilt).point)
            )
        }
    }

    private func draw(_ context: GraphicsContext, _ wire: Wire, _ thick: Double) {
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

    /// What's beside the bow, in the colour of the ground.
    private func drawCorners(_ context: GraphicsContext, _ pane: Pane, _ size: CGSize, _ ground: Color) {
        let (place, home) = (pane.place, pane.home)
        let round = 20.0
        let left = home.minX > 1, right = home.maxX < size.width - 1
        let top = home.minY > 1, bottom = home.maxY < size.height - 1
        func corner(_ x: Double, _ y: Double, _ across: Double, _ down: Double) {
            var path = Path()
            // A little further out than the picture goes.
            path.move(to: CGPoint(x: x - across, y: y - down))
            path.addLine(to: CGPoint(x: x + across * round, y: y - down))
            path.addLine(to: CGPoint(x: x + across * round, y: y))
            path.addArc(tangent1End: CGPoint(x: x, y: y), tangent2End: CGPoint(x: x, y: y + down * round), radius: round)
            path.addLine(to: CGPoint(x: x - across, y: y + down * round))
            path.closeSubpath()
            context.fill(path, with: .color(ground))
        }
        if left, top { corner(place.minX, place.minY, 1, 1) }
        if right, top { corner(place.maxX, place.minY, -1, 1) }
        if left, bottom { corner(place.minX, place.maxY, 1, -1) }
        if right, bottom { corner(place.maxX, place.maxY, -1, -1) }
    }
}
