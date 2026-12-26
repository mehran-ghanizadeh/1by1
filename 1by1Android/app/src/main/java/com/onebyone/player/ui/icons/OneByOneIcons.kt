package com.onebyone.player.ui.icons

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.unit.dp

object OneByOneIcons {
    private fun icon(
        name: String,
        block: ImageVector.Builder.() -> Unit,
    ): ImageVector = ImageVector.Builder(
        name = name,
        defaultWidth = 24.dp,
        defaultHeight = 24.dp,
        viewportWidth = 24f,
        viewportHeight = 24f,
    ).apply(block).build()

    val Play: ImageVector by lazy {
        icon("Play") {
            path(fill = SolidColor(Color.Black)) {
                moveTo(7f, 5f)
                lineTo(19f, 12f)
                lineTo(7f, 19f)
                close()
            }
        }
    }

    val Pause: ImageVector by lazy {
        icon("Pause") {
            path(fill = SolidColor(Color.Black)) {
                moveTo(6f, 5f); lineTo(10f, 5f); lineTo(10f, 19f); lineTo(6f, 19f); close()
                moveTo(14f, 5f); lineTo(18f, 5f); lineTo(18f, 19f); lineTo(14f, 19f); close()
            }
        }
    }

    val Stop: ImageVector by lazy {
        icon("Stop") {
            path(fill = SolidColor(Color.Black)) {
                moveTo(6f, 6f); lineTo(18f, 6f); lineTo(18f, 18f); lineTo(6f, 18f); close()
            }
        }
    }

    val Previous: ImageVector by lazy {
        icon("Previous") {
            path(fill = SolidColor(Color.Black)) {
                moveTo(6f, 6f); lineTo(8.5f, 6f); lineTo(8.5f, 18f); lineTo(6f, 18f); close()
                moveTo(18f, 6f); lineTo(9.5f, 12f); lineTo(18f, 18f); close()
            }
        }
    }

    val Next: ImageVector by lazy {
        icon("Next") {
            path(fill = SolidColor(Color.Black)) {
                moveTo(6f, 6f); lineTo(14.5f, 12f); lineTo(6f, 18f); close()
                moveTo(15.5f, 6f); lineTo(18f, 6f); lineTo(18f, 18f); lineTo(15.5f, 18f); close()
            }
        }
    }

    val Repeat: ImageVector by lazy {
        icon("Repeat") {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(17f, 3f); lineTo(20f, 6f); lineTo(17f, 9f)
                moveTo(4f, 11f); lineTo(4f, 9f)
                curveTo(4f, 7.34f, 5.34f, 6f, 7f, 6f)
                lineTo(20f, 6f)
                moveTo(7f, 21f); lineTo(4f, 18f); lineTo(7f, 15f)
                moveTo(20f, 13f); lineTo(20f, 15f)
                curveTo(20f, 16.66f, 18.66f, 18f, 17f, 18f)
                lineTo(4f, 18f)
            }
        }
    }

    val RepeatOne: ImageVector by lazy {
        icon("RepeatOne") {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(17f, 3f); lineTo(20f, 6f); lineTo(17f, 9f)
                moveTo(4f, 11f); lineTo(4f, 9f)
                curveTo(4f, 7.34f, 5.34f, 6f, 7f, 6f)
                lineTo(20f, 6f)
                moveTo(7f, 21f); lineTo(4f, 18f); lineTo(7f, 15f)
                moveTo(20f, 13f); lineTo(20f, 15f)
                curveTo(20f, 16.66f, 18.66f, 18f, 17f, 18f)
                lineTo(4f, 18f)
                moveTo(12f, 9.5f); lineTo(12f, 14.5f)
                moveTo(10.8f, 10.7f); lineTo(12f, 9.5f)
            }
        }
    }

    val Shuffle: ImageVector by lazy {
        icon("Shuffle") {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(16f, 4f); lineTo(20f, 4f); lineTo(20f, 8f)
                moveTo(4f, 18f); lineTo(9f, 18f); lineTo(15f, 6f); lineTo(20f, 4f)
                moveTo(16f, 20f); lineTo(20f, 20f); lineTo(20f, 16f)
                moveTo(4f, 6f); lineTo(9f, 6f); lineTo(15f, 18f); lineTo(20f, 20f)
            }
        }
    }

    val Equalizer: ImageVector by lazy {
        icon("Equalizer") {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
            ) {
                moveTo(6f, 4f); lineTo(6f, 20f)
                moveTo(12f, 4f); lineTo(12f, 20f)
                moveTo(18f, 4f); lineTo(18f, 20f)
                moveTo(4f, 9f); lineTo(8f, 9f)
                moveTo(10f, 15f); lineTo(14f, 15f)
                moveTo(16f, 11f); lineTo(20f, 11f)
            }
        }
    }

    val Settings: ImageVector by lazy {
        icon("Settings") {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 1.8f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(12f, 15.2f)
                curveTo(13.77f, 15.2f, 15.2f, 13.77f, 15.2f, 12f)
                curveTo(15.2f, 10.23f, 13.77f, 8.8f, 12f, 8.8f)
                curveTo(10.23f, 8.8f, 8.8f, 10.23f, 8.8f, 12f)
                curveTo(8.8f, 13.77f, 10.23f, 15.2f, 12f, 15.2f)
                close()
                moveTo(19.4f, 15f)
                lineTo(20.9f, 16.2f); lineTo(19.1f, 19.3f); lineTo(17.3f, 18.6f)
                lineTo(15.7f, 19.5f); lineTo(15.4f, 21.4f); lineTo(11.8f, 21.4f)
                lineTo(11.5f, 19.5f); lineTo(9.9f, 18.6f); lineTo(8.1f, 19.3f)
                lineTo(6.3f, 16.2f); lineTo(7.8f, 15f); lineTo(7.8f, 13.1f)
                lineTo(6.3f, 11.9f); lineTo(8.1f, 8.8f); lineTo(9.9f, 9.5f)
                lineTo(11.5f, 8.6f); lineTo(11.8f, 6.7f); lineTo(15.4f, 6.7f)
                lineTo(15.7f, 8.6f); lineTo(17.3f, 9.5f); lineTo(19.1f, 8.8f)
                lineTo(20.9f, 11.9f); lineTo(19.4f, 13.1f); close()
            }
        }
    }

    val Folder: ImageVector by lazy {
        icon("Folder") {
            path(
                fill = SolidColor(Color.Black),
                pathFillType = PathFillType.NonZero,
            ) {
                moveTo(3f, 6f)
                curveTo(3f, 4.9f, 3.9f, 4f, 5f, 4f)
                lineTo(9.5f, 4f)
                lineTo(11.5f, 6f)
                lineTo(19f, 6f)
                curveTo(20.1f, 6f, 21f, 6.9f, 21f, 8f)
                lineTo(21f, 18f)
                curveTo(21f, 19.1f, 20.1f, 20f, 19f, 20f)
                lineTo(5f, 20f)
                curveTo(3.9f, 20f, 3f, 19.1f, 3f, 18f)
                close()
            }
        }
    }

    val FolderOpen: ImageVector by lazy {
        icon("FolderOpen") {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 1.8f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(3f, 18f); lineTo(3f, 6f)
                curveTo(3f, 5.17f, 3.67f, 4.5f, 4.5f, 4.5f)
                lineTo(9.2f, 4.5f); lineTo(11f, 6.5f); lineTo(18.5f, 6.5f)
                curveTo(19.33f, 6.5f, 20f, 7.17f, 20f, 8f)
                lineTo(20f, 10f)
                moveTo(3f, 18f); lineTo(5.6f, 10.5f); lineTo(21.5f, 10.5f)
                lineTo(18.9f, 18f); close()
            }
        }
    }

    val AudioNote: ImageVector by lazy {
        icon("AudioNote") {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 1.8f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(9f, 17f); lineTo(9f, 6f); lineTo(19f, 4.5f); lineTo(19f, 15.5f)
                moveTo(9f, 10f); lineTo(19f, 8.5f)
            }
            path(fill = SolidColor(Color.Black)) {
                moveTo(7f, 19.5f)
                curveTo(8.38f, 19.5f, 9.5f, 18.38f, 9.5f, 17f)
                curveTo(9.5f, 15.62f, 8.38f, 14.5f, 7f, 14.5f)
                curveTo(5.62f, 14.5f, 4.5f, 15.62f, 4.5f, 17f)
                curveTo(4.5f, 18.38f, 5.62f, 19.5f, 7f, 19.5f)
                close()
                moveTo(17f, 18f)
                curveTo(18.38f, 18f, 19.5f, 16.88f, 19.5f, 15.5f)
                curveTo(19.5f, 14.12f, 18.38f, 13f, 17f, 13f)
                curveTo(15.62f, 13f, 14.5f, 14.12f, 14.5f, 15.5f)
                curveTo(14.5f, 16.88f, 15.62f, 18f, 17f, 18f)
                close()
            }
        }
    }

    val UpArrow: ImageVector by lazy {
        icon("UpArrow") {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 2f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(12f, 19f); lineTo(12f, 5f)
                moveTo(6f, 11f); lineTo(12f, 5f); lineTo(18f, 11f)
            }
        }
    }

    val Volume: ImageVector by lazy {
        icon("Volume") {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(4f, 9.5f); lineTo(8.5f, 9.5f); lineTo(13.5f, 5.5f)
                lineTo(13.5f, 18.5f); lineTo(8.5f, 14.5f); lineTo(4f, 14.5f); close()
                moveTo(16.8f, 9f); curveTo(18.2f, 10.6f, 18.2f, 13.4f, 16.8f, 15f)
                moveTo(19.2f, 6.8f); curveTo(21.6f, 9.6f, 21.6f, 14.4f, 19.2f, 17.2f)
            }
        }
    }

    val Close: ImageVector by lazy {
        icon("Close") {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
            ) {
                moveTo(6.5f, 6.5f); lineTo(17.5f, 17.5f)
                moveTo(17.5f, 6.5f); lineTo(6.5f, 17.5f)
            }
        }
    }

    val Reset: ImageVector by lazy {
        // Circular counter-clockwise undo arrow, matching the Windows assets/icons/reset.svg
        // (16x16 artwork scaled by 1.5 into the 24x24 viewport).
        icon("Reset") {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 2.1f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(4.8f, 7.8f)
                arcTo(7.95f, 7.95f, 0f, true, true, 4.2f, 14.1f)
                moveTo(4.65f, 2.85f); lineTo(4.65f, 8.1f); lineTo(9.9f, 8.1f)
            }
        }
    }

    val ChevronDown: ImageVector by lazy {
        icon("ChevronDown") {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(7f, 10f); lineTo(12f, 15f); lineTo(17f, 10f)
            }
        }
    }

    val VolumeMute: ImageVector by lazy {
        icon("VolumeMute") {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(4f, 9.5f); lineTo(8.5f, 9.5f); lineTo(13.5f, 5.5f)
                lineTo(13.5f, 18.5f); lineTo(8.5f, 14.5f); lineTo(4f, 14.5f); close()
                moveTo(16.5f, 9.5f); lineTo(21f, 14.5f)
                moveTo(21f, 9.5f); lineTo(16.5f, 14.5f)
            }
        }
    }

    val Share: ImageVector by lazy {
        icon("Share") {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 1.8f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(15.5f, 6.5f); lineTo(8.5f, 10.8f)
                moveTo(8.5f, 13.2f); lineTo(15.5f, 17.5f)
            }
            path(fill = SolidColor(Color.Black)) {
                moveTo(18f, 3.5f); curveTo(19.38f, 3.5f, 20.5f, 4.62f, 20.5f, 6f)
                curveTo(20.5f, 7.38f, 19.38f, 8.5f, 18f, 8.5f)
                curveTo(16.62f, 8.5f, 15.5f, 7.38f, 15.5f, 6f)
                curveTo(15.5f, 4.62f, 16.62f, 3.5f, 18f, 3.5f); close()
                moveTo(6f, 9.5f); curveTo(7.38f, 9.5f, 8.5f, 10.62f, 8.5f, 12f)
                curveTo(8.5f, 13.38f, 7.38f, 14.5f, 6f, 14.5f)
                curveTo(4.62f, 14.5f, 3.5f, 13.38f, 3.5f, 12f)
                curveTo(3.5f, 10.62f, 4.62f, 9.5f, 6f, 9.5f); close()
                moveTo(18f, 15.5f); curveTo(19.38f, 15.5f, 20.5f, 16.62f, 20.5f, 18f)
                curveTo(20.5f, 19.38f, 19.38f, 20.5f, 18f, 20.5f)
                curveTo(16.62f, 20.5f, 15.5f, 19.38f, 15.5f, 18f)
                curveTo(15.5f, 16.62f, 16.62f, 15.5f, 18f, 15.5f); close()
            }
        }
    }

    val Rename: ImageVector by lazy {
        icon("Rename") {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 1.8f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(4f, 20f); lineTo(8.2f, 19f); lineTo(18.8f, 8.4f)
                lineTo(15.6f, 5.2f); lineTo(5f, 15.8f); close()
                moveTo(13.8f, 7f); lineTo(17f, 10.2f)
            }
        }
    }

    val Delete: ImageVector by lazy {
        icon("Delete") {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 1.8f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(4.5f, 6.5f); lineTo(19.5f, 6.5f)
                moveTo(9f, 6.5f); lineTo(9.8f, 4.2f); lineTo(14.2f, 4.2f); lineTo(15f, 6.5f)
                moveTo(6.5f, 6.5f); lineTo(7.4f, 19.2f)
                curveTo(7.45f, 19.8f, 7.95f, 20.2f, 8.55f, 20.2f)
                lineTo(15.45f, 20.2f)
                curveTo(16.05f, 20.2f, 16.55f, 19.8f, 16.6f, 19.2f)
                lineTo(17.5f, 6.5f)
                moveTo(10.2f, 10.5f); lineTo(10.2f, 16.5f)
                moveTo(13.8f, 10.5f); lineTo(13.8f, 16.5f)
            }
        }
    }

    val Info: ImageVector by lazy {
        icon("Info") {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 1.8f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(12f, 3.5f)
                curveTo(16.69f, 3.5f, 20.5f, 7.31f, 20.5f, 12f)
                curveTo(20.5f, 16.69f, 16.69f, 20.5f, 12f, 20.5f)
                curveTo(7.31f, 20.5f, 3.5f, 16.69f, 3.5f, 12f)
                curveTo(3.5f, 7.31f, 7.31f, 3.5f, 12f, 3.5f); close()
                moveTo(12f, 11f); lineTo(12f, 16.2f)
                moveTo(12f, 7.8f); lineTo(12f, 8.2f)
            }
        }
    }
}
