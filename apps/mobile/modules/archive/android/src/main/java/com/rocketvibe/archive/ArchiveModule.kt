package com.rocketvibe.archive

import android.net.Uri
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import expo.modules.kotlin.records.Field
import expo.modules.kotlin.records.Record
import java.io.BufferedOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.util.zip.Deflater
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream

class ArchiveEntry : Record {
  @Field val name: String = ""
  @Field val path: String = ""
  @Field val time: Double = 0.0
  @Field val compress: Boolean = false
}

/** A chat export's zip, written on the module's own thread: media are never read by JS. */
class ArchiveModule : Module() {
  override fun definition() = ModuleDefinition {
    Name("Archive")

    AsyncFunction("zip") { target: String, entries: List<ArchiveEntry> ->
      val out = local(target)
      val partial = File(out.parentFile, out.name + ".part")
      try {
        ZipOutputStream(BufferedOutputStream(FileOutputStream(partial))).use { zip ->
          for (entry in entries) {
            zip.setLevel(if (entry.compress) Deflater.DEFAULT_COMPRESSION else Deflater.NO_COMPRESSION)
            zip.putNextEntry(ZipEntry(entry.name).apply { time = entry.time.toLong() })
            local(entry.path).inputStream().use { it.copyTo(zip) }
            zip.closeEntry()
          }
        }
        if (!partial.renameTo(out)) throw IOException("Archive not renamed")
      } catch (e: Exception) {
        partial.delete()
        throw e
      }
    }
  }

  private fun local(uri: String): File = File(Uri.parse(uri).path ?: throw IOException("Unreadable path"))
}
