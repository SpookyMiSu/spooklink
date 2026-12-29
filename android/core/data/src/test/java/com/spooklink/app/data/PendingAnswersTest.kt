package com.spooklink.app.data

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.jsonArray
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class PendingAnswersTest {
    private fun single(id: String, options: List<String>) = PendingQuestion(
        id = id,
        header = "H",
        question = "Q?",
        options = options,
        multiSelect = false,
        allowFreeformInput = true,
    )

    private fun multi(id: String, options: List<String>) = PendingQuestion(
        id = id,
        header = "H",
        question = "Q?",
        options = options,
        multiSelect = true,
    )

    private fun free(id: String) = PendingQuestion(
        id = id,
        header = "H",
        question = "Q?",
        options = emptyList(),
    )

    @Test
    fun buildsSingleSelectWithFreeform() {
        val answers = buildQuestionAnswers(
            listOf(single("call-1:0", listOf("A", "B"))),
            selections = mapOf("call-1:0" to setOf("B")),
            freeTexts = mapOf("call-1:0" to "nota"),
        )
        val value = answers.jsonObject["call-1:0"]?.jsonObject
        assertEquals("B", value?.get("selectedValue")?.jsonPrimitive?.content)
        assertEquals("nota", value?.get("freeformValue")?.jsonPrimitive?.content)
    }

    @Test
    fun buildsMultiSelectArrayAndFreeformOnly() {
        val answers = buildQuestionAnswers(
            listOf(
                multi("c:0", listOf("A", "B")),
                single("c:1", listOf("X", "Y")),
                free("c:2"),
            ),
            selections = mapOf("c:0" to setOf("A", "B")),
            freeTexts = mapOf("c:1" to "solo texto", "c:2" to "respuesta libre"),
        )
        val multiValue = answers.jsonObject["c:0"]?.jsonObject
        val selected = multiValue?.get("selectedValues")?.jsonArray?.map { it.jsonPrimitive.content }
        assertEquals(listOf("A", "B"), selected)

        val selectValue = answers.jsonObject["c:1"]?.jsonObject
        assertEquals("solo texto", selectValue?.get("freeformValue")?.jsonPrimitive?.content)
        assertTrue(selectValue?.containsKey("selectedValue") == false)

        assertEquals("respuesta libre", answers.jsonObject["c:2"]?.jsonPrimitive?.content)
    }

    @Test
    fun skipsQuestionsWithoutAnswer() {
        val answers = buildQuestionAnswers(
            listOf(single("c:0", listOf("A"))),
            selections = emptyMap(),
            freeTexts = emptyMap(),
        )
        assertTrue(answers.isEmpty())
    }

    @Test
    fun serializesAnswersAsJson() {
        val answers = buildQuestionAnswers(
            listOf(single("call-9:0", listOf("Si", "No"))),
            selections = mapOf("call-9:0" to setOf("Si")),
            freeTexts = emptyMap(),
        )
        val encoded = Json.encodeToString(kotlinx.serialization.json.JsonObject.serializer(), answers)
        assertTrue(encoded.contains("\"call-9:0\""))
        assertTrue(encoded.contains("\"selectedValue\":\"Si\""))
    }
}
