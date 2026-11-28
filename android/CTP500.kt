package com.ctp500

import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothSocket
import java.io.OutputStream
import java.util.UUID

/**
 * Kotlin wrapper over the Rust `ctp500-jni` library.
 *
 * The Rust core builds ESC/POS bytes; this class owns the Android Bluetooth
 * transport. Classic SPP RFCOMM channel 1 is the CTP500's native path and is
 * available on Android (unlike iOS).
 *
 * Requires `android.permission.BLUETOOTH_CONNECT` on Android 12+.
 */
class CTP500 private constructor() {
    enum class Align(val value: Int) {
        LEFT(0), CENTER(1), RIGHT(2)
    }

    companion object {
        const val SPP_UUID_STRING = "00001101-0000-1000-8000-00805F9B34FB"
        val SPP_UUID: UUID = UUID.fromString(SPP_UUID_STRING)

        init {
            System.loadLibrary("ctp500_jni")
        }

        @JvmStatic
        private external fun nativeStatusRequest(channel: Byte): ByteArray

        @JvmStatic
        private external fun nativeTextJob(
            utf8: ByteArray,
            align: Int,
            bold: Boolean,
            widthScale: Int,
            heightScale: Int,
            feedLines: Int
        ): ByteArray

        @JvmStatic
        private external fun nativeImageJob(
            pixels: ByteArray,
            width: Int,
            height: Int,
            feedLines: Int
        ): ByteArray

        @JvmStatic
        private external fun nativeParseStatusJson(data: ByteArray): String?

        /** `RS G n`; channel 3 is the only one that answers on the tested unit. */
        fun statusRequest(channel: Int = 3): ByteArray =
            nativeStatusRequest(channel.toByte())

        fun textJob(
            text: String,
            align: Align = Align.LEFT,
            bold: Boolean = false,
            widthScale: Int = 1,
            heightScale: Int = 1,
            feedLines: Int = 3
        ): ByteArray =
            nativeTextJob(
                text.toByteArray(Charsets.UTF_8),
                align.value,
                bold,
                widthScale,
                heightScale,
                feedLines
            )

        /** `pixels`: one byte per dot, non-zero = black. */
        fun imageJob(
            pixels: ByteArray,
            width: Int,
            height: Int,
            feedLines: Int = 3
        ): ByteArray =
            nativeImageJob(pixels, width, height, feedLines)

        fun blackRows(rows: Int, width: Int = 384): ByteArray =
            imageJob(ByteArray(width * rows) { 1 }, width, rows, 3)

        fun parseStatusJson(data: ByteArray): String? =
            nativeParseStatusJson(data)
    }
}

/** Classic SPP transport for the CTP500. */
class CTP500Printer(private val socket: BluetoothSocket) {
    private val out: OutputStream = socket.outputStream

    fun send(bytes: ByteArray) {
        out.write(bytes)
        out.flush()
    }

    fun status(channel: Int = 3) = send(CTP500.statusRequest(channel))

    fun printText(
        text: String,
        align: CTP500.Align = CTP500.Align.LEFT,
        bold: Boolean = false,
        feedLines: Int = 3
    ) = send(CTP500.textJob(text, align, bold, feedLines = feedLines))

    fun printImage(pixels: ByteArray, width: Int, height: Int, feedLines: Int = 3) =
        send(CTP500.imageJob(pixels, width, height, feedLines))

    fun printBlackRows(rows: Int, width: Int = 384) =
        send(CTP500.blackRows(rows, width))

    fun close() {
        runCatching { socket.close() }
    }

    companion object {
        /**
         * Connect to a paired printer by MAC address.
         *
         * `adapter.cancelDiscovery()` is required before RFCOMM connect.
         * On Android 12+, callers must hold BLUETOOTH_CONNECT.
         */
        fun connect(adapter: BluetoothAdapter, macAddress: String): CTP500Printer {
            val device = adapter.getRemoteDevice(macAddress)
            adapter.cancelDiscovery()
            val socket = device.createRfcommSocketToServiceRecord(CTP500.SPP_UUID)
            socket.connect()
            return CTP500Printer(socket)
        }
    }
}
