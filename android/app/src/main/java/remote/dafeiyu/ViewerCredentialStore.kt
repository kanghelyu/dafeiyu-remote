package remote.dafeiyu

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import org.json.JSONObject
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Device metadata is plaintext; session passwords exist only as authenticated AES-GCM ciphertext. */
object ViewerCredentialStore {
    private const val METADATA = "viewer_devices"
    private const val CIPHERTEXT = "viewer_credentials"
    private const val KEYSTORE = "AndroidKeyStore"
    private const val KEY_ALIAS = "dfy.android.viewer-credentials.v1"
    private const val VERSION = 1
    private const val IV_BYTES = 12
    private const val TAG_BYTES = 16
    private const val MAX_CIPHERTEXT_CHARS = 2048
    private const val MAX_DEVICES = 64

    data class Device(
        val id: String,
        val name: String,
        val host: String,
        val port: Int,
        val fingerprint: String = "",
        val favorite: Boolean = false,
        val lastUsedAt: Long = 0L,
    )

    @Synchronized
    fun list(context: Context): List<Device> {
        val preferences = context.applicationContext.getSharedPreferences(METADATA, Context.MODE_PRIVATE)
        return preferences.all.keys.mapNotNull { key -> decodeDevice(preferences.getString(key, null)) }
            .sortedWith(compareByDescending<Device> { it.favorite }.thenByDescending { it.lastUsedAt })
            .take(MAX_DEVICES)
    }

    /** Returns a connection-ready password, or null when its ciphertext/key is unavailable. */
    @Synchronized
    fun loadSecret(context: Context, id: String): String? {
        val preferences = context.applicationContext.getSharedPreferences(CIPHERTEXT, Context.MODE_PRIVATE)
        val encoded = preferences.getString(id, null) ?: return null
        return try {
            if (encoded.length > MAX_CIPHERTEXT_CHARS) return null
            val stored = Base64.decode(encoded, Base64.NO_WRAP)
            if (stored.size !in VERSION + IV_BYTES + TAG_BYTES + 6..VERSION + IV_BYTES + TAG_BYTES + 1024 ||
                stored[0].toInt() != VERSION
            ) return null
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, secretKey(), GCMParameterSpec(TAG_BYTES * 8, stored, VERSION, IV_BYTES))
            String(cipher.doFinal(stored, VERSION + IV_BYTES, stored.size - VERSION - IV_BYTES), Charsets.UTF_8)
                .takeIf { ViewerHelpers.validPassword(it) }
        } catch (_: Exception) {
            null
        }
    }

    @Synchronized
    fun save(context: Context, device: Device, password: String) {
        require(ViewerHelpers.validPassword(password)) { "Invalid session password" }
        require(ViewerHelpers.validManualHost(device.host) && device.port in 1..65_535) { "Invalid saved endpoint" }
        val existing = list(context).firstOrNull { it.id == device.id }
        require(existing != null || list(context).size < MAX_DEVICES) { "Saved device limit reached" }
        val payload = encrypt(password)
        val ciphertext = context.applicationContext.getSharedPreferences(CIPHERTEXT, Context.MODE_PRIVATE)
        check(ciphertext.edit().putString(device.id, payload).commit()) { "Unable to save encrypted credential" }
        writeMetadata(context, device)
    }

    @Synchronized
    fun rename(context: Context, id: String, name: String) {
        updateMetadata(context, id) { it.copy(name = cleanName(name)) }
    }

    @Synchronized
    fun setFavorite(context: Context, id: String, favorite: Boolean) {
        updateMetadata(context, id) { it.copy(favorite = favorite) }
    }

    @Synchronized
    fun touch(context: Context, id: String, now: Long = System.currentTimeMillis()) {
        updateMetadata(context, id) { it.copy(lastUsedAt = now) }
    }

    @Synchronized
    fun delete(context: Context, id: String) {
        val app = context.applicationContext
        app.getSharedPreferences(CIPHERTEXT, Context.MODE_PRIVATE).edit().remove(id).commit()
        app.getSharedPreferences(METADATA, Context.MODE_PRIVATE).edit().remove(id).commit()
    }

    private fun updateMetadata(context: Context, id: String, transform: (Device) -> Device) {
        val preferences = context.applicationContext.getSharedPreferences(METADATA, Context.MODE_PRIVATE)
        val device = decodeDevice(preferences.getString(id, null)) ?: return
        writeMetadata(context, transform(device))
    }

    private fun writeMetadata(context: Context, device: Device) {
        val json = JSONObject().apply {
            put("id", device.id)
            put("name", cleanName(device.name))
            put("host", device.host)
            put("port", device.port)
            put("fingerprint", device.fingerprint)
            put("favorite", device.favorite)
            put("lastUsedAt", device.lastUsedAt)
        }
        check(context.applicationContext.getSharedPreferences(METADATA, Context.MODE_PRIVATE)
            .edit().putString(device.id, json.toString()).commit()) { "Unable to save device metadata" }
    }

    private fun decodeDevice(value: String?): Device? {
        if (value == null || value.length > 2048) return null
        return try {
            val json = JSONObject(value)
            val id = json.getString("id")
            val host = json.getString("host")
            val port = json.getInt("port")
            val rawFingerprint = json.optString("fingerprint")
            val fingerprint = ViewerHelpers.normalizeFingerprint(rawFingerprint).orEmpty()
            if (id.length !in 1..64 || id.any { it !in "0123456789abcdef-" } ||
                !ViewerHelpers.validManualHost(host) || port !in 1..65_535 ||
                (rawFingerprint.isNotBlank() && fingerprint.isEmpty())
            ) return null
            Device(
                id = id,
                name = cleanName(json.optString("name")),
                host = host.removePrefix("[").removeSuffix("]"),
                port = port,
                fingerprint = fingerprint,
                favorite = json.optBoolean("favorite", false),
                lastUsedAt = json.optLong("lastUsedAt", 0L).coerceAtLeast(0L),
            )
        } catch (_: Exception) {
            null
        }
    }

    private fun cleanName(value: String): String = value.trim().take(64)

    private fun encrypt(password: String): String {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, secretKey())
        val encrypted = cipher.doFinal(password.toByteArray(Charsets.UTF_8))
        return Base64.encodeToString(byteArrayOf(VERSION.toByte()) + cipher.iv + encrypted, Base64.NO_WRAP)
    }

    private fun secretKey(): SecretKey {
        val keyStore = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (keyStore.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(
            KeyGenParameterSpec.Builder(
                KEY_ALIAS,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .setRandomizedEncryptionRequired(true)
                .build(),
        )
        return generator.generateKey()
    }
}
