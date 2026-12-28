package xyz.t3500000.tether.calls

/** Whom to show where there's only room for one. */
class Watching {
    private var last: Tile? = null

    /**
     * Whoever has the whole display; or else a shared screen; or else, of
     * those with a camera, the one who talks. While nobody talks it stays as
     * it is, also when their camera goes off and nobody else has one on, or
     * when they drop out for a moment.
     */
    fun choose(tiles: List<Tile>, full: String?, shows: (Tile) -> Boolean = { it.video != null && !it.undecryptable }): Tile? {
        val others = tiles.filter { !it.local }
        val seen = others.filter(shows)
        val key = last?.key
        val next = seen.firstOrNull { it.key == full }
            ?: seen.firstOrNull { it.screen }
            ?: seen.firstOrNull { it.key == key && it.speaking }
            ?: seen.firstOrNull { it.speaking }
            ?: seen.firstOrNull { it.key == key }
            ?: seen.firstOrNull()
            ?: others.firstOrNull { it.key == key }
            ?: others.firstOrNull { !it.screen }
            ?: last?.copy(video = null)
        last = next
        return next
    }
}
