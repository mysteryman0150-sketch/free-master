# JNA looks up the native interface and its methods by reflection.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keep class dev.freemaster.core.** { *; }
-dontwarn java.awt.*
