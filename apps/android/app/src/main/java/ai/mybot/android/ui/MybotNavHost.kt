package ai.mybot.android.ui

import ai.mybot.android.ui.chat.ChatScreen
import ai.mybot.android.ui.connect.ConnectScreen
import ai.mybot.android.ui.sessions.SessionsScreen
import androidx.compose.runtime.Composable
import androidx.navigation.NavType
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.rememberNavController
import androidx.navigation.navArgument

object Routes {
    const val SESSIONS = "sessions"
    const val CONNECT = "connect"
    const val CHAT = "chat"
}

@Composable
fun MybotNavHost() {
    val nav = rememberNavController()
    NavHost(navController = nav, startDestination = Routes.SESSIONS) {
        composable(Routes.SESSIONS) {
            SessionsScreen(
                onOpen = { id -> nav.navigate("${Routes.CHAT}/$id") },
                onSettings = { nav.navigate(Routes.CONNECT) },
            )
        }
        composable(Routes.CONNECT) {
            ConnectScreen(onDone = { nav.popBackStack() })
        }
        composable(
            route = "${Routes.CHAT}/{id}",
            arguments = listOf(navArgument("id") { type = NavType.StringType }),
        ) { entry ->
            val id = entry.arguments?.getString("id").orEmpty()
            ChatScreen(
                sessionId = id,
                onBack = { nav.popBackStack() },
                onSessions = { nav.popBackStack(Routes.SESSIONS, false) },
            )
        }
    }
}
