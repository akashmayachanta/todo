# Written by scripts/android-native.mjs. Edit it there, not here.
-keep class * extends androidx.room.RoomDatabase { <init>(); }
-keep class androidx.work.impl.WorkDatabase_Impl { <init>(); }
-keep class dev.tasks.app.** { *; }
