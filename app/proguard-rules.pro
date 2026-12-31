-keep class com.eduzapa.zlauncher.NativeBridge {
    native <methods>;
}
-keep class com.eduzapa.zlauncher.HomeAccessibilityService { *; }
-keep class com.eduzapa.zlauncher.BootReceiver { *; }
-keep class com.eduzapa.zlauncher.UpdateInstallReceiver { *; }
-keep class tv.projectivy.plugin.wallpaperprovider.api.** { *; }
-keep interface tv.projectivy.plugin.wallpaperprovider.api.** { *; }
-keepclassmembers class * implements android.os.Parcelable {
    public static final ** CREATOR;
}
