package io.github.cloudqiu.spo2tracker.acceptance

import android.graphics.BitmapFactory
import androidx.test.platform.app.InstrumentationRegistry
import com.google.mlkit.vision.common.InputImage
import io.github.cloudqiu.spo2tracker.adapters.camera.barcodeScanner
import io.github.cloudqiu.spo2tracker.adapters.pairing.QrPayloadParser
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The QR code of the dashboard, read by the scanner of the app.
 *
 * The image of the test is the QR code of the payload of the contract, the one
 * of `api/fixtures/pairing.json`. The camera of an emulator of the acceptance
 * run shows the room of the virtual scene, which stands too far away to read a
 * code of this size, so the code is read here by the very scanner that the
 * camera of the app uses.
 */
class QrCodeReaderTest {
    private val context = InstrumentationRegistry.getInstrumentation().context

    @Test
    fun theScannerOfTheAppReadsTheCodeOfTheDashboard() {
        val scanner = barcodeScanner()
        try {
            val image = context.assets.open("pairing-qr.png").use {
                BitmapFactory.decodeStream(it)
            }
            assertNotNull("the image of the code is there", image)

            val finished = CountDownLatch(1)
            var value: String? = null
            scanner.process(InputImage.fromBitmap(image!!, 0))
                .addOnSuccessListener { codes ->
                    value = codes.firstNotNullOfOrNull { it.rawValue }
                }
                .addOnCompleteListener { finished.countDown() }

            assertTrue(
                "the scanner reads the code",
                finished.await(30, TimeUnit.SECONDS),
            )
            assertEquals(PAYLOAD, value)

            val code = QrPayloadParser.parse(value!!)
            assertEquals("https://192.168.1.42:8443/api/v1", code.endpoint)
            assertEquals("RBNvo1WzZ4oRRq0W9-hknpT7T8If536DEMBg9hyq_4o", code.serverKeySha256)
            assertEquals("example_pairing_code_v1", code.pairingCode)
        } finally {
            scanner.close()
        }
    }

    private companion object {
        /** The payload of the contract, the one of `api/fixtures/pairing.json`. */
        const val PAYLOAD =
            "{\"version\":1,\"endpoint\":\"https://192.168.1.42:8443/api/v1\"," +
                "\"server_key_sha256\":\"RBNvo1WzZ4oRRq0W9-hknpT7T8If536DEMBg9hyq_4o\"," +
                "\"pairing_code\":\"example_pairing_code_v1\"," +
                "\"expires_at\":\"2026-12-06T06:05:00Z\"}"
    }
}