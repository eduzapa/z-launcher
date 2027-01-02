package com.eduzapa.zlauncher

import android.app.Activity
import android.app.Dialog
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.StateListDrawable
import android.util.TypedValue
import android.view.Gravity
import android.view.ViewGroup
import android.view.Window
import android.view.WindowManager
import android.widget.LinearLayout
import android.widget.TextView
import kotlin.math.roundToInt

/**
 * Pure-SDK D-pad dialog explaining Android 13/14+ Restricted Settings blocking
 * for sideloaded APKs and how to unlock Accessibility (or skip it if already default).
 */
object RestrictedAccessibilityDialog {
    fun show(
        activity: Activity,
        packageName: String,
        isSystemDefault: Boolean,
        onOpenAppInfo: () -> Unit,
        onOpenAccessibility: () -> Unit,
        onDismissed: () -> Unit,
    ): Dialog {
        val density = activity.resources.displayMetrics.density
        fun dp(value: Int): Int = (value * density).roundToInt()

        val dialog = Dialog(activity)
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE)
        dialog.setCancelable(true)
        dialog.setCanceledOnTouchOutside(true)

        val card = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            background = GradientDrawable().apply {
                cornerRadius = dp(24).toFloat()
                setColor(Color.argb(242, 22, 26, 36))
                setStroke(dp(1), Color.argb(56, 255, 255, 255))
            }
            setPadding(dp(28), dp(26), dp(28), dp(24))
        }

        val eyebrow = TextView(activity).apply {
            text = "ANDROID 13+ · AJUSTES RESTRINGIDOS"
            setTextColor(Color.rgb(255, 208, 118))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f)
            typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
            letterSpacing = 0.04f
        }
        card.addView(eyebrow)

        val title = TextView(activity).apply {
            text = "Accesibilidad bloqueada por el sistema"
            setTextColor(Color.WHITE)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 20f)
            typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
            setPadding(0, dp(6), 0, dp(14))
        }
        card.addView(title)

        if (isSystemDefault) {
            val defaultBanner = TextView(activity).apply {
                text = "Z-Launcher ya es tu launcher predeterminado del sistema: normalmente no necesitas activar Accesibilidad en este dispositivo."
                setTextColor(Color.rgb(174, 245, 204))
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
                typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
                setLineSpacing(dp(2).toFloat(), 1f)
                background = GradientDrawable().apply {
                    cornerRadius = dp(12).toFloat()
                    setColor(Color.argb(48, 40, 196, 112))
                    setStroke(dp(1), Color.argb(96, 86, 228, 148))
                }
                setPadding(dp(14), dp(10), dp(14), dp(10))
            }
            card.addView(
                defaultBanner,
                LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                ).apply {
                    bottomMargin = dp(14)
                },
            )
        }

        val explanation = TextView(activity).apply {
            text = "Android 13/14 bloquea Accesibilidad en APKs instalados desde archivos locales (el interruptor hace el amago y vuelve a apagarse)."
            setTextColor(Color.argb(220, 255, 255, 255))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13.5f)
            setLineSpacing(dp(2).toFloat(), 1f)
        }
        card.addView(
            explanation,
            LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            ).apply {
                bottomMargin = dp(12)
            },
        )

        val step1 = TextView(activity).apply {
            text = "1. Abre «Info de la app» y activa «Permitir ajustes restringidos» si tu TV muestra esa opción."
            setTextColor(Color.argb(200, 255, 255, 255))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            setLineSpacing(dp(2).toFloat(), 1f)
        }
        card.addView(
            step1,
            LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            ).apply {
                bottomMargin = dp(6)
            },
        )

        val step2 = TextView(activity).apply {
            text = "2. Si no aparece (ej. Xiaomi TV Box / Google TV 14), desbloquéala por ADB o reinstala con adb install:"
            setTextColor(Color.argb(200, 255, 255, 255))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            setLineSpacing(dp(2).toFloat(), 1f)
        }
        card.addView(
            step2,
            LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            ).apply {
                bottomMargin = dp(10)
            },
        )

        val commandBox = TextView(activity).apply {
            text = "adb shell appops set $packageName ACCESS_RESTRICTED_SETTINGS allow"
            setTextColor(Color.rgb(166, 218, 255))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
            typeface = Typeface.MONOSPACE
            setLineSpacing(dp(2).toFloat(), 1f)
            background = GradientDrawable().apply {
                cornerRadius = dp(12).toFloat()
                setColor(Color.argb(185, 10, 12, 18))
                setStroke(dp(1), Color.argb(46, 255, 255, 255))
            }
            setPadding(dp(14), dp(10), dp(14), dp(10))
        }
        card.addView(
            commandBox,
            LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            ).apply {
                bottomMargin = dp(20)
            },
        )

        val buttonsRow = LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.END or Gravity.CENTER_VERTICAL
        }

        fun buildPillButton(label: String, onClick: () -> Unit): TextView = TextView(activity).apply {
            text = label
            setTextColor(
                ColorStateList(
                    arrayOf(intArrayOf(android.R.attr.state_focused), intArrayOf()),
                    intArrayOf(Color.rgb(16, 18, 24), Color.WHITE),
                ),
            )
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
            gravity = Gravity.CENTER
            isFocusable = true
            isFocusableInTouchMode = true
            isClickable = true
            background = StateListDrawable().apply {
                addState(
                    intArrayOf(android.R.attr.state_focused),
                    GradientDrawable().apply {
                        cornerRadius = dp(20).toFloat()
                        setColor(Color.argb(235, 248, 250, 255))
                    },
                )
                addState(
                    intArrayOf(),
                    GradientDrawable().apply {
                        cornerRadius = dp(20).toFloat()
                        setColor(Color.argb(36, 255, 255, 255))
                        setStroke(dp(1), Color.argb(64, 255, 255, 255))
                    },
                )
            }
            setPadding(dp(16), dp(9), dp(16), dp(9))
            setOnClickListener { onClick() }
        }

        val appInfoBtn = buildPillButton("Info de la app") {
            dialog.dismiss()
            onOpenAppInfo()
        }
        val accessibilityBtn = buildPillButton("Abrir Accesibilidad") {
            dialog.dismiss()
            onOpenAccessibility()
        }
        val closeBtn = buildPillButton("Cerrar") {
            dialog.dismiss()
        }

        buttonsRow.addView(
            appInfoBtn,
            LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            ),
        )
        buttonsRow.addView(
            accessibilityBtn,
            LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            ).apply {
                leftMargin = dp(10)
            },
        )
        buttonsRow.addView(
            closeBtn,
            LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            ).apply {
                leftMargin = dp(10)
            },
        )

        card.addView(
            buttonsRow,
            LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            ),
        )

        dialog.setContentView(card)
        dialog.window?.apply {
            setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
            addFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND)
            setDimAmount(0.72f)
            val width = minOf(dp(640), (activity.resources.displayMetrics.widthPixels * 0.88f).roundToInt())
            setLayout(width, ViewGroup.LayoutParams.WRAP_CONTENT)
            setGravity(Gravity.CENTER)
        }
        dialog.setOnDismissListener { onDismissed() }
        dialog.show()
        if (isSystemDefault) {
            closeBtn.requestFocus()
        } else {
            appInfoBtn.requestFocus()
        }
        return dialog
    }
}
