package io.github.cloudqiu.spo2tracker.domain

import java.util.UUID

/**
 * The upload of the readings of a phone.
 *
 * The backend answers a batch with one receipt per revision. A receipt that is
 * not a refusal tells the phone that the backend has the revision, so the
 * phone may forget it. A refused revision stays on the phone, because the
 * backend did not take it.
 */
object Upload {
    /** The most revisions one batch may carry. */
    const val MAXIMUM_BATCH_SIZE: Int = 100
}

/**
 * The outcome of one revision in a batch.
 */
enum class ReceiptStatus {
    /** The backend keeps this revision. */
    Stored,

    /** The backend had this very revision already. */
    Duplicate,

    /** The backend has a newer revision of this reading. */
    Superseded,

    /** The backend refused this revision. */
    Rejected,
}

/**
 * The receipt of one revision.
 */
data class UploadReceipt(
    val readingId: UUID,
    val revision: Int,
    val status: ReceiptStatus,
    val error: UploadError? = null,
) {
    /**
     * Whether the backend has this revision.
     *
     * Only a refused revision stays on the phone, so only it is sent again.
     */
    val isAcknowledged: Boolean
        get() = status != ReceiptStatus.Rejected
}

/**
 * Why the backend refused a revision.
 */
data class UploadError(
    val code: String,
    val detail: String,
)

/**
 * Why an upload did not happen.
 */
enum class UploadFailure {
    /** The phone is not paired with a backend yet. */
    NotPaired,

    /** The backend could not be reached. */
    Unreachable,

    /** The backend refused the batch. */
    Refused,

    /** The credential of the phone is not valid any more. */
    CredentialRefused,

    /** The answer of the backend is not usable. */
    Malformed,
}

/** An upload that did not happen. */
sealed class UploadException(val kind: UploadFailure, message: String) : Exception(message)

class NotPairedException : UploadException(
    UploadFailure.NotPaired,
    "The phone is not paired with a backend yet.",
)

class UploadUnreachableException(reason: String) : UploadException(
    UploadFailure.Unreachable,
    "The backend could not be reached: " + reason,
)

class UploadRefusedException(reason: String) : UploadException(
    UploadFailure.Refused,
    "The backend refused the batch: " + reason,
)

class CredentialRefusedException : UploadException(
    UploadFailure.CredentialRefused,
    "The credential of the phone is not valid any more.",
)

class MalformedUploadAnswerException(reason: String) : UploadException(
    UploadFailure.Malformed,
    "The answer of the backend is not usable: " + reason,
)
