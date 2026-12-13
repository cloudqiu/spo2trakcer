package io.github.cloudqiu.spo2tracker.adapters.camera

import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import com.google.mlkit.vision.barcode.BarcodeScanner
import com.google.mlkit.vision.barcode.BarcodeScannerOptions
import com.google.mlkit.vision.barcode.BarcodeScanning
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.common.InputImage

/**
 * Reads the QR codes of the camera.
 *
 * The model of the scanner is part of the app, so the phone needs no download
 * and no connection to read a code. The first code that is read is reported and
 * the scanner stops, so a code that is held in front of the camera is read once.
 */
class QrCodeAnalyzer(private val onCode: (String) -> Unit) : ImageAnalysis.Analyzer, AutoCloseable {
    private val scanner: BarcodeScanner = barcodeScanner()

    private var reported = false

    override fun analyze(image: ImageProxy) {
        val media = image.image
        if (media == null || reported) {
            image.close()
            return
        }
        val input = InputImage.fromMediaImage(media, image.imageInfo.rotationDegrees)
        scanner.process(input)
            .addOnSuccessListener { codes ->
                val value = codes.firstNotNullOfOrNull { it.rawValue }
                if (value != null && !reported) {
                    reported = true
                    onCode(value)
                }
            }
            .addOnCompleteListener { image.close() }
    }

    override fun close() {
        scanner.close()
    }
}

/**
 * The scanner of the QR codes.
 *
 * The model of the scanner is part of the app, so the phone needs no download
 * and no connection to read a code. The scanner reads the QR codes only, so a
 * code of another kind is not mistaken for one.
 */
internal fun barcodeScanner(): BarcodeScanner = BarcodeScanning.getClient(
    BarcodeScannerOptions.Builder()
        .setBarcodeFormats(Barcode.FORMAT_QR_CODE)
        .build(),
)
