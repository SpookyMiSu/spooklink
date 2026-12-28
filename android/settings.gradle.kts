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
    }
}

rootProject.name = "SpookLink"

include(":app")
include(":core:designsystem")
include(":core:data")
include(":core:connection")
include(":feature:pairing")
include(":feature:sessions")
include(":feature:settings")
