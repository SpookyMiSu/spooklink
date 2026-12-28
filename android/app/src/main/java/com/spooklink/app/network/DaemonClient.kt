package com.spooklink.app.network

import com.spooklink.app.data.EquipmentInfo
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.IOException

@Serializable
data class PairClaimRequest(
    val pcId: String,
    val code: String,
    val deviceId: String,
    val deviceName: String,
)

@Serializable
data class PairClaimResponse(
    val token: String,
    val deviceId: String = "",
    val equipment: EquipmentInfo = EquipmentInfo(),
)

object DaemonClient {
    private val json = Json { ignoreUnknownKeys = true }
    private val mediaType = "application/json".toMediaType()

    suspend fun claim(
        host: String,
        port: Int,
        fingerprint: String,
        pcId: String,
        code: String,
        deviceId: String,
        deviceName: String,
    ): PairClaimResponse = withContext(Dispatchers.IO) {
        val client = pinnedClient(fingerprint)
        val payload = json.encodeToString(
            PairClaimRequest.serializer(),
            PairClaimRequest(pcId = pcId, code = code, deviceId = deviceId, deviceName = deviceName),
        )
        val request = Request.Builder()
            .url("https://$host:$port/v1/pair/claim")
            .post(payload.toRequestBody(mediaType))
            .build()
        client.newCall(request).execute().use { response ->
            val text = response.body?.string().orEmpty()
            if (!response.isSuccessful) {
                throw IOException("Emparejamiento rechazado (HTTP ${response.code}): $text")
            }
            json.decodeFromString(PairClaimResponse.serializer(), text)
        }
    }
}
