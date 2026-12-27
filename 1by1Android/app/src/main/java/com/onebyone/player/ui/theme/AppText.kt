package com.onebyone.player.ui.theme

import androidx.compose.foundation.text.BasicText
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.takeOrElse
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.TextUnit

/**
 * Drop-in replacement for Material 3 [androidx.compose.material3.Text] that draws Latin characters
 * with the English font selected in Settings and Persian/Arabic characters with the selected
 * Persian font (per-script spans), so mixed titles honour both choices.
 * When [fontFamily] is explicitly provided, it is respected directly without script-span override.
 */
@Composable
fun Text(
    text: String,
    modifier: Modifier = Modifier,
    color: Color = Color.Unspecified,
    fontSize: TextUnit = TextUnit.Unspecified,
    fontStyle: FontStyle? = null,
    fontWeight: FontWeight? = null,
    fontFamily: FontFamily? = null,
    letterSpacing: TextUnit = TextUnit.Unspecified,
    textDecoration: TextDecoration? = null,
    textAlign: TextAlign? = null,
    lineHeight: TextUnit = TextUnit.Unspecified,
    overflow: TextOverflow = TextOverflow.Clip,
    softWrap: Boolean = true,
    maxLines: Int = Int.MAX_VALUE,
    minLines: Int = 1,
    onTextLayout: ((TextLayoutResult) -> Unit)? = null,
    style: TextStyle = LocalTextStyle.current,
) {
    val english = LocalEnglishFontFamily.current
    val persian = LocalPersianFontFamily.current
    val annotated = remember(text, english, persian, fontFamily) {
        if (fontFamily != null) AnnotatedString(text) else OneByOneFonts.scriptAnnotated(text, english, persian)
    }
    RenderText(
        annotated = annotated,
        defaultFontFamily = fontFamily ?: english,
        modifier = modifier,
        color = color,
        fontSize = fontSize,
        fontStyle = fontStyle,
        fontWeight = fontWeight,
        letterSpacing = letterSpacing,
        textDecoration = textDecoration,
        textAlign = textAlign,
        lineHeight = lineHeight,
        overflow = overflow,
        softWrap = softWrap,
        maxLines = maxLines,
        minLines = minLines,
        onTextLayout = onTextLayout,
        style = style,
    )
}

/** Annotated variant: keeps existing spans; adds script font spans unless a font family is forced. */
@Composable
fun Text(
    text: AnnotatedString,
    modifier: Modifier = Modifier,
    color: Color = Color.Unspecified,
    fontSize: TextUnit = TextUnit.Unspecified,
    fontStyle: FontStyle? = null,
    fontWeight: FontWeight? = null,
    fontFamily: FontFamily? = null,
    letterSpacing: TextUnit = TextUnit.Unspecified,
    textDecoration: TextDecoration? = null,
    textAlign: TextAlign? = null,
    lineHeight: TextUnit = TextUnit.Unspecified,
    overflow: TextOverflow = TextOverflow.Clip,
    softWrap: Boolean = true,
    maxLines: Int = Int.MAX_VALUE,
    minLines: Int = 1,
    onTextLayout: ((TextLayoutResult) -> Unit)? = null,
    style: TextStyle = LocalTextStyle.current,
) {
    val english = LocalEnglishFontFamily.current
    val persian = LocalPersianFontFamily.current
    val annotated = remember(text, english, persian, fontFamily) {
        if (fontFamily != null) text else withScriptFonts(text, english, persian)
    }
    RenderText(
        annotated = annotated,
        defaultFontFamily = fontFamily ?: english,
        modifier = modifier,
        color = color,
        fontSize = fontSize,
        fontStyle = fontStyle,
        fontWeight = fontWeight,
        letterSpacing = letterSpacing,
        textDecoration = textDecoration,
        textAlign = textAlign,
        lineHeight = lineHeight,
        overflow = overflow,
        softWrap = softWrap,
        maxLines = maxLines,
        minLines = minLines,
        onTextLayout = onTextLayout,
        style = style,
    )
}

@Composable
private fun RenderText(
    annotated: AnnotatedString,
    defaultFontFamily: FontFamily,
    modifier: Modifier,
    color: Color,
    fontSize: TextUnit,
    fontStyle: FontStyle?,
    fontWeight: FontWeight?,
    letterSpacing: TextUnit,
    textDecoration: TextDecoration?,
    textAlign: TextAlign?,
    lineHeight: TextUnit,
    overflow: TextOverflow,
    softWrap: Boolean,
    maxLines: Int,
    minLines: Int,
    onTextLayout: ((TextLayoutResult) -> Unit)?,
    style: TextStyle,
) {
    val resolvedColor = color.takeOrElse { style.color.takeOrElse { LocalContentColor.current } }
    val merged = style.merge(
        TextStyle(
            color = resolvedColor,
            fontSize = fontSize,
            fontWeight = fontWeight,
            textAlign = textAlign ?: TextAlign.Unspecified,
            lineHeight = lineHeight,
            fontFamily = defaultFontFamily,
            textDecoration = textDecoration,
            fontStyle = fontStyle,
            letterSpacing = letterSpacing,
        )
    )
    BasicText(
        text = annotated,
        modifier = modifier,
        style = merged,
        onTextLayout = onTextLayout ?: {},
        overflow = overflow,
        softWrap = softWrap,
        maxLines = maxLines,
        minLines = minLines,
    )
}

/** Adds script font spans underneath any existing spans of [text]. */
fun withScriptFonts(text: AnnotatedString, english: FontFamily, persian: FontFamily): AnnotatedString {
    val scripted = OneByOneFonts.scriptAnnotated(text.text, english, persian)
    if (text.spanStyles.isEmpty() && text.paragraphStyles.isEmpty()) return scripted
    val builder = AnnotatedString.Builder(scripted)
    for (range in text.spanStyles) builder.addStyle(range.item, range.start, range.end)
    for (range in text.paragraphStyles) builder.addStyle(range.item, range.start, range.end)
    return builder.toAnnotatedString()
}

/** Visual transformation for text fields: applies the English / Persian fonts per script. */
class ScriptFontVisualTransformation(
    private val english: FontFamily,
    private val persian: FontFamily,
) : androidx.compose.ui.text.input.VisualTransformation {
    override fun filter(text: AnnotatedString): androidx.compose.ui.text.input.TransformedText =
        androidx.compose.ui.text.input.TransformedText(
            OneByOneFonts.scriptAnnotated(text.text, english, persian),
            androidx.compose.ui.text.input.OffsetMapping.Identity,
        )

    override fun equals(other: Any?): Boolean =
        other is ScriptFontVisualTransformation && other.english == english && other.persian == persian

    override fun hashCode(): Int = english.hashCode() * 31 + persian.hashCode()
}

@Composable
fun rememberScriptFontVisualTransformation(): androidx.compose.ui.text.input.VisualTransformation {
    val english = LocalEnglishFontFamily.current
    val persian = LocalPersianFontFamily.current
    return remember(english, persian) { ScriptFontVisualTransformation(english, persian) }
}
