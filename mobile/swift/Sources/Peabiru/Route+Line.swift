extension Route {
    /// The part of the line from a maneuver, by its place in `maneuvers`, to
    /// the next: what is driven after it.
    public func line(after maneuver: Int) -> ArraySlice<Coordinate> {
        let next = min(maneuver + 1, maneuvers.count - 1)
        return line[Int(maneuvers[maneuver].lineIndex)...Int(maneuvers[next].lineIndex)]
    }
}
