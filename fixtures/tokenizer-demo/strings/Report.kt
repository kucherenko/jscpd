package report

val banner = """
    Files: src/*.kt, ${names.size} in all
    // no comment either
"""

fun summary(items: List<Item>, rate: Double): String {
    val total = items.sumOf { it.price * it.count }
    val discount = if (total > 100.0) total * rate else 0.0
    val lines = items.map { item -> "${item.name}: ${item.price}" }
    return lines.joinToString("\n") + "\ntotal ${total - discount}"
}
