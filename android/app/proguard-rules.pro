# Native JNI bridge entry points
-keep class com.shiin.exifcleaner.NativeBridge { *; }
-keepclasseswithmembernames,includedescriptorclasses class com.shiin.exifcleaner.NativeBridge {
    native <methods>;
}
-keep class com.shiin.exifcleaner.PhotoMetadata { *; }
-keep class com.shiin.exifcleaner.GpsCoords { *; }
-keep class com.shiin.exifcleaner.MetadataResponse { *; }
