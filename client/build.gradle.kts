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
                implementation("org.jetbrains.compose.components:components-resources:1.10.3")
                implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.7.3")
                implementation("org.jetbrains:markdown:0.7.17")
            }
        }
        commonTest.dependencies {
            implementation(kotlin("test"))
        }
        getByName("desktopTest").dependencies {
            implementation("org.jetbrains.compose.ui:ui-test:1.10.3")
        }
        getByName("desktopMain") {
            kotlin.srcDir("desktopApp/src/main/kotlin")
            dependencies {
                implementation(compose.desktop.currentOs)
            }
        }
    }
}

compose.resources {
    packageOfResClass = "legos.studio.resources"
}

compose.desktop {
    application {
        mainClass = "legos.studio.DesktopKt"
        nativeDistributions {
            packageName = "Legos"
            packageVersion = "0.1.0"
            modules("java.net.http")
        }
    }
}
