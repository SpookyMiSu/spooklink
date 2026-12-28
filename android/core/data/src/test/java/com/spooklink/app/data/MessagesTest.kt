package com.spooklink.app.data

import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class MessagesTest {
    private val json = Json { ignoreUnknownKeys = true }

    @Test
    fun parsesSnapshotWithPendingQuestion() {
        val raw = """
            {
              "type": "snapshot",
              "protocol": 1,
              "equipment": { "id": "pc-1", "name": "PC" },
              "sessions": [
                {
                  "sessionId": "s1",
                  "project": "spooklink",
                  "windowId": null,
                  "status": "needs_input",
                  "tool": "vscode_askQuestions",
                  "startedAt": "2026-12-28T21:17:11.891Z",
                  "lastActivityAt": "2026-12-28T21:17:11.891Z",
                  "pendingAction": {
                    "kind": "question",
                    "tool": "vscode_askQuestions",
                    "title": "Alcance",
                    "questions": [
                      { "header": "Alcance", "question": "Con que arrancamos?", "options": ["Fase 0"] }
                    ]
                  }
                }
              ]
            }
        """.trimIndent()

        val snapshot = json.decodeFromString(SnapshotMessage.serializer(), raw)
        assertEquals("pc-1", snapshot.equipment.id)
        assertEquals(1, snapshot.sessions.size)
        val session = snapshot.sessions.first()
        assertEquals(SessionStatus.NeedsInput, SessionStatus.fromWire(session.status))
        assertEquals("Con que arrancamos?", session.pendingAction?.questions?.firstOrNull()?.question)
    }

    @Test
    fun parsesSessionUpdatedAndRemoved() {
        val updated = """
            {
              "type": "session_updated",
              "session": {
                "sessionId": "s1",
                "project": "spooklink",
                "status": "done",
                "startedAt": "2026-12-28T21:17:11.891Z",
                "lastActivityAt": "2026-12-28T21:17:30.000Z"
              }
            }
        """.trimIndent()
        val parsed = json.decodeFromString(SessionUpdatedMessage.serializer(), updated)
        assertEquals("done", parsed.session.status)
        assertTrue(parsed.session.pendingAction == null)

        val removed = json.decodeFromString(
            SessionRemovedMessage.serializer(),
            """{"type":"session_removed","sessionId":"s1"}""",
        )
        assertEquals("s1", removed.sessionId)
    }

    @Test
    fun parsesFocusResult() {
        val parsed = json.decodeFromString(
            FocusResultMessage.serializer(),
            """{"type":"focus_result","sessionId":"s1","ok":true,"windowId":"w1"}""",
        )
        assertEquals("s1", parsed.sessionId)
        assertTrue(parsed.ok)
        assertEquals("w1", parsed.windowId)
    }

    @Test
    fun unknownStatusFallsBackToUnknown() {
        assertEquals(SessionStatus.Unknown, SessionStatus.fromWire("algo_nuevo"))
    }
}
