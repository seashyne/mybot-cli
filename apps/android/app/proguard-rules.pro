# sshj pulls in optional security providers we do not ship.
-dontwarn org.bouncycastle.**
-dontwarn org.slf4j.**
-keep class net.schmizz.sshj.** { *; }
