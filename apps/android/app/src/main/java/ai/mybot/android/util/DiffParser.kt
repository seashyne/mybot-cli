package ai.mybot.android.util

enum class DiffKind { META, HUNK, NOTE, ADD, DEL }

data class DiffLine(val kind: DiffKind, val text: String)

/** Mirrors apps/desktop/src/diff.ts so both clients color a diff the same way. */
object DiffParser {
    fun parse(text: String): List<DiffLine> = text.lines().map { line ->
        when {
            line.startsWith("+++") || line.startsWith("---") -> DiffLine(DiffKind.META, line)
            line.startsWith("@@") -> DiffLine(DiffKind.HUNK, line)
            line.startsWith("+ … (") || line.startsWith("- … (") -> DiffLine(DiffKind.NOTE, line)
            line.startsWith("+ ") -> DiffLine(DiffKind.ADD, line.substring(2))
            line.startsWith("- ") -> DiffLine(DiffKind.DEL, line.substring(2))
            else -> DiffLine(DiffKind.NOTE, line)
        }
    }

    fun counts(lines: List<DiffLine>): Pair<Int, Int> {
        val added = lines.count { it.kind == DiffKind.ADD }
        val removed = lines.count { it.kind == DiffKind.DEL }
        return added to removed
    }

    fun looksLikeDiff(detail: String): Boolean =
        detail.startsWith("--- ") || detail.startsWith("+++ ") || detail.startsWith("@@ ")
}
