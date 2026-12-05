plugins {
    kotlin("multiplatform") version "2.3.20"
    id("org.jetbrains.kotlin.plugin.compose") version "2.3.20"
    id("org.jetbrains.compose") version "1.10.3"
}

kotlin {
    jvm("desktop")
    sourceSets {
        commonMain {
            kotlin.srcDir("shared/src/commonMain/kotlin")
            dependencies {
                implementation("org.jetbrains.compose.foundation:foundation:1.10.3")
            }
        }
        getByName("desktopMain") {
            kotlin.srcDir("desktopApp/src/main/kotlin")
            dependencies {
                implementation(compose.desktop.currentOs)
            }
        }
    }
}

compose.desktop {
    application {
        mainClass = "legos.spike.DesktopKt"
    }
}
