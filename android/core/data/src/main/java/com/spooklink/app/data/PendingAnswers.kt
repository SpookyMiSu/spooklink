package com.spooklink.app.data

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/**
 * Construye el objeto `answers` que espera VS Code para el carrusel de
 * `vscode_askQuestions`: la clave es el id interno de la pregunta y el valor
 * replica el formato del widget (opcion unica, seleccion multiple o texto).
 */
fun buildQuestionAnswers(
    questions: List<PendingQuestion>,
    selections: Map<String, Set<String>>,
    freeTexts: Map<String, String>,
): JsonObject {
    val result = linkedMapOf<String, kotlinx.serialization.json.JsonElement>()
    for (question in questions) {
        val key = question.id.ifBlank { question.header }
        if (key.isBlank()) {
            continue
        }
        val selected = selections[question.id] ?: selections[question.header] ?: emptySet()
        val text = (freeTexts[question.id] ?: freeTexts[question.header] ?: "").trim()
        val value = buildQuestionValue(question, selected, text) ?: continue
        result[key] = value
    }
    return JsonObject(result)
}

private fun buildQuestionValue(
    question: PendingQuestion,
    selected: Set<String>,
    text: String,
): kotlinx.serialization.json.JsonElement? {
    if (question.options.isEmpty()) {
        return if (text.isNotEmpty()) JsonPrimitive(text) else null
    }
    if (question.multiSelect) {
        if (selected.isNotEmpty()) {
            val fields = linkedMapOf<String, kotlinx.serialization.json.JsonElement>(
                "selectedValues" to JsonArray(selected.map { JsonPrimitive(it) }),
            )
            if (text.isNotEmpty()) {
                fields["freeformValue"] = JsonPrimitive(text)
            }
            return JsonObject(fields)
        }
        return if (text.isNotEmpty()) JsonPrimitive(text) else null
    }
    val first = selected.firstOrNull()
    if (first != null) {
        val fields = linkedMapOf<String, kotlinx.serialization.json.JsonElement>(
            "selectedValue" to JsonPrimitive(first),
        )
        if (text.isNotEmpty()) {
            fields["freeformValue"] = JsonPrimitive(text)
        }
        return JsonObject(fields)
    }
    if (text.isNotEmpty()) {
        return JsonObject(mapOf("freeformValue" to JsonPrimitive(text)))
    }
    return null
}
