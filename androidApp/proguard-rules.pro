# JNI: the Rust library looks these methods up by name.
-keep class com.wansaw.netapp.NetspotCore { *; }
-keepclassmembers class com.wansaw.netapp.NetspotCore { native <methods>; }
