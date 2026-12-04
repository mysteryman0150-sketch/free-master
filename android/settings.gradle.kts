pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
        maven { url = uri("https://www.jitpack.io") } // FreeReflection, used by the engine
    }
}
rootProject.name = "FreeMaster"
include(":app")

// Virtualization engine: BlackBox (Apache 2.0), see blackbox/LICENSE and ../NOTICE
include(":Bcore", ":black-reflection", ":compiler")
project(":Bcore").projectDir = file("blackbox/Bcore")
project(":black-reflection").projectDir = file("blackbox/black-reflection")
project(":compiler").projectDir = file("blackbox/compiler")
