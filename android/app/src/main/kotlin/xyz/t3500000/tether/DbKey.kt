package xyz.t3500000.tether

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * The key for the encrypted database: 32 random bytes, stored sealed by a key
 * that lives in the Android Keystore and never leaves it.
 */
object DbKey {
    private const val ALIAS = "tether-database"

    private fun file(context: Context) = File(context.noBackupFilesDir, "database.key")

    /** Without it nobody can ever open the database again. */
    fun exists(context: Context) = file(context).exists()

    /** Made the first time. */
    fun get(context: Context): ByteArray {
        val file = file(context)
        val sealing = sealingKey()
        if (file.exists()) {
            val sealed = file.readBytes()
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, sealing, GCMParameterSpec(128, sealed, 0, 12))
            return cipher.doFinal(sealed, 12, sealed.size - 12)
        }
        val key = ByteArray(32).also { SecureRandom().nextBytes(it) }
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, sealing)
        val temporary = File(file.path + ".new")
        temporary.outputStream().use {
            it.write(cipher.iv + cipher.doFinal(key))
            // On the disk for certain before there's anything it opens.
            it.fd.sync()
        }
        check(temporary.renameTo(file)) { "Couldn't save the database key." }
        return key
    }

    /** With its database gone too: a new account gets a new key. */
    fun delete(context: Context) {
        file(context).delete()
    }

    private fun sealingKey(): SecretKey {
        val keyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (keyStore.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        generator.init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return generator.generateKey()
    }
}
