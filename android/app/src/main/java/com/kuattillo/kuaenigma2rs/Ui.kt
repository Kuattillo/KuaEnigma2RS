package com.kuattillo.kuaenigma2rs

import android.app.Activity
import android.app.UiModeManager
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.content.ContextCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import coil.compose.AsyncImage
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.videolan.libvlc.util.VLCVideoLayout
import java.text.SimpleDateFormat
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.TextStyle
import java.util.Date
import java.util.Locale

private val KuaBg = Color(0xFF070D14)
private val KuaPanel = Color(0xFF0B1620)
private val KuaPanel2 = Color(0xFF0F1E2A)
private val KuaLine = Color(0xFF22303F)
private val KuaText = Color(0xFFE9F2F7)
private val KuaMuted = Color(0xFFB9C9D8)
private val KuaDim = Color(0xFF97ABBD)
private val KuaAccent = Color(0xFF2FE3C4)
private val KuaAmber = Color(0xFFFBBF24)
private val KuaRed = Color(0xFFF87171)
private val KuaGreen = Color(0xFF34D399)
private val KuaViolet = Color(0xFFA78BFA)
private val KuaBlue = Color(0xFF60A5FA)
private val KuaLime = Color(0xFFA3E635)
private val KuaIndigo = Color(0xFF818CF8)

private val kuaColors = darkColorScheme(
    primary = KuaAccent,
    onPrimary = Color(0xFF04120F),
    background = KuaBg,
    onBackground = KuaText,
    surface = KuaPanel,
    onSurface = KuaText,
    surfaceVariant = KuaPanel2,
    onSurfaceVariant = KuaMuted,
    outline = KuaLine,
    error = KuaRed
)

@Composable
fun KuaTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = kuaColors) {
        Surface(modifier = Modifier.fillMaxSize(), color = KuaBg, contentColor = KuaText) {
            content()
        }
    }
}

enum class DeviceKind { PHONE, TABLET, TV }

private fun deviceKind(context: Context): DeviceKind {
    val ui = context.getSystemService(Context.UI_MODE_SERVICE) as android.app.UiModeManager
    if (ui.currentModeType == Configuration.UI_MODE_TYPE_TELEVISION ||
        context.packageManager.hasSystemFeature(PackageManager.FEATURE_LEANBACK)
    ) return DeviceKind.TV
    val smallest = context.resources.configuration.smallestScreenWidthDp
    return if (smallest >= 600) DeviceKind.TABLET else DeviceKind.PHONE
}

@Composable
fun AppRoot(activity: ComponentActivity) {
    val context = LocalContext.current
    val prefs = remember { Prefs(context) }
    var profile by remember { mutableStateOf(prefs.profile()) }
    var editing by remember { mutableStateOf(!profile.configured) }
    if (editing) {
        SetupScreen(
            initial = profile,
            canCancel = profile.configured,
            onCancel = { editing = false },
            onDone = { saved ->
                prefs.save(saved)
                profile = saved
                editing = false
            }
        )
    } else {
        HomeScreen(profile = profile, onEdit = { editing = true })
    }
}

@Composable
private fun SetupScreen(
    initial: Profile,
    canCancel: Boolean,
    onCancel: () -> Unit,
    onDone: (Profile) -> Unit
) {
    var step by remember { mutableIntStateOf(if (initial.configured) 1 else 0) }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val network = remember { NetworkInfo(context) }

    var mode by remember { mutableStateOf(initial.mode) }
    var localHost by remember { mutableStateOf(initial.localHost) }
    var wanHost by remember { mutableStateOf(initial.wanHost) }
    var webifPort by remember { mutableStateOf(if (initial.webifPort > 0) initial.webifPort.toString() else "") }
    var streamPort by remember { mutableStateOf(if (initial.streamPort > 0) initial.streamPort.toString() else "") }
    var user by remember { mutableStateOf(initial.user) }
    var password by remember { mutableStateOf(initial.password) }
    var bouquet by remember { mutableStateOf(initial.bouquet) }
    var homeSsid by remember { mutableStateOf(initial.homeSsid) }
    var detectMsg by remember { mutableStateOf("") }
    var testing by remember { mutableStateOf(false) }
    var testMsg by remember { mutableStateOf("") }
    var testOk by remember { mutableStateOf(false) }
    var bouquets by remember { mutableStateOf<List<BouquetInfo>>(emptyList()) }

    val profile = Profile(
        mode = mode,
        localHost = localHost,
        wanHost = wanHost,
        webifPort = webifPort.toIntOrNull() ?: 0,
        streamPort = streamPort.toIntOrNull() ?: 0,
        user = user,
        password = password,
        bouquet = bouquet,
        homeSsid = homeSsid
    )

    val portsOk = (webifPort.toIntOrNull() ?: 0) in 1..65535 && (streamPort.toIntOrNull() ?: 0) in 1..65535
    val canSave = profile.configured && portsOk
    var loadingBouquets by remember { mutableStateOf(false) }
    var bouquetError by remember { mutableStateOf("") }

    fun refreshBouquets() {
        if (!canSave || loadingBouquets) return
        loadingBouquets = true
        bouquetError = ""
        scope.launch {
            val result = withContext(Dispatchers.IO) {
                runCatching {
                    val conn = Resolver.resolve(profile, network.isVpn(), network.isWifi(), network.ssid())
                    EnigmaClient(profile, conn).bouquets()
                }
            }
            loadingBouquets = false
            result.onSuccess { list ->
                bouquets = list
                if (list.isEmpty()) {
                    bouquetError = "El deco no devolvió ningún bouquet."
                } else {
                    if (list.none { it.name.equals(bouquet, true) }) {
                        bouquet = list.firstOrNull { it.name.contains("IPLUSHD", true) }?.name ?: list.first().name
                    }
                }
            }.onFailure { bouquetError = it.message ?: "No se pudo leer la lista de bouquets" }
        }
    }

    LaunchedEffect(step, canSave, localHost, wanHost, webifPort, streamPort) {
        if (step == 1 && canSave && bouquets.isEmpty()) {
            delay(650)
            refreshBouquets()
        }
    }

    val ssidPermission = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { granted ->
        if (granted.values.any { it }) {
            val ssid = network.ssid()
            if (ssid != null) {
                homeSsid = ssid
                detectMsg = "WiFi de casa guardada: $ssid"
            } else {
                detectMsg = "No se pudo leer el nombre de la WiFi; se usará la prueba local."
            }
        } else {
            detectMsg = "Sin permiso de ubicación no se puede leer el SSID; se usará la prueba local."
        }
    }

    BackHandler(enabled = step == 1 && canCancel) { onCancel() }

    Box(Modifier.fillMaxSize().background(KuaBg)) {
        Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
            if (step == 0) {
                Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(22.dp)) {
                    BrandHeader()
                    Spacer(Modifier.height(22.dp))
                    Text("Antes de empezar", fontSize = 12.sp, color = KuaDim, fontWeight = FontWeight.Bold, letterSpacing = 1.sp)
                    Spacer(Modifier.height(8.dp))
                    InfoCard(Icons.Default.Tv, KuaAccent, "Deco Enigma2 encendido", "Vu+, Zgemma, Dreambox… con OpenWebif en red.")
                    InfoCard(Icons.Default.Language, KuaBlue, "IP local o DDNS", "La IP del deco en casa, o tu nombre dinámico fuera.")
                    InfoCard(Icons.Default.SettingsEthernet, KuaAmber, "Puertos del deco", "El webif y el vídeo usan los puertos que hayas puesto en tu deco; no hay valores universales. Para WAN, redirige ambos TCP en el router.")
                    InfoCard(Icons.Default.Wifi, KuaViolet, "WiFi de casa o VPN", "Para usar la IP local sin abrir puertos.")
                    Spacer(Modifier.height(10.dp))
                    WarningCard(KuaAmber, "Sin servidor no hay transcodificación remota. LibVLC decodifica MPEG-2 y AC-3 por software en el dispositivo; en 1080i puede consumir batería.")
                    WarningCard(KuaRed, "Abrir el webif y el vídeo a Internet expone el deco. Mejor VPN (WireGuard/Tailscale) o un proxy HTTPS con autenticación. La app no añade login al webif.")
                    Spacer(Modifier.height(10.dp))
                    Button(onClick = { step = 1 }, Modifier.fillMaxWidth().height(48.dp)) { Text("Configurar conexión") }
                    if (canCancel) {
                        TextButton(onClick = onCancel, Modifier.fillMaxWidth()) { Text("Cancelar", color = KuaMuted) }
                    }
                    Text("Android 8 o superior · sin servidor ni Docker", color = KuaDim, fontSize = 9.sp, modifier = Modifier.fillMaxWidth().padding(top = 8.dp))
                }
            } else {
                Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(18.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        if (canCancel) {
                            IconButton(onClick = onCancel) { Icon(Icons.Default.ArrowBack, null, tint = KuaMuted) }
                        }
                        Text("Conexión al deco", fontSize = 18.sp, fontWeight = FontWeight.Bold)
                    }
                    Spacer(Modifier.height(6.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        ModeChip("Automático", mode == ConnMode.AUTO) { mode = ConnMode.AUTO }
                        ModeChip("Casa", mode == ConnMode.LOCAL) { mode = ConnMode.LOCAL }
                        ModeChip("Fuera", mode == ConnMode.WAN) { mode = ConnMode.WAN }
                    }
                    Spacer(Modifier.height(10.dp))
                    Surface(color = KuaPanel2, contentColor = KuaText, shape = RoundedCornerShape(12.dp), border = BorderStroke(1.dp, KuaLine)) {
                        Column(Modifier.padding(12.dp)) {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Text(
                                    when {
                                        network.isVpn() -> "VPN activa"
                                        network.isWifi() -> "WiFi conectada"
                                        else -> "Red móvil"
                                    },
                                    color = KuaGreen, fontSize = 12.sp, fontWeight = FontWeight.SemiBold
                                )
                                Spacer(Modifier.weight(1f))
                                TextButton(onClick = {
                                    val perms = buildList {
                                        add(android.Manifest.permission.ACCESS_FINE_LOCATION)
                                        if (Build.VERSION.SDK_INT >= 33) add(android.Manifest.permission.NEARBY_WIFI_DEVICES)
                                    }
                                    val missing = perms.filter {
                                        ContextCompat.checkSelfPermission(context, it) != PackageManager.PERMISSION_GRANTED
                                    }
                                    if (missing.isEmpty()) {
                                        val ssid = network.ssid()
                                        if (ssid != null) {
                                            homeSsid = ssid
                                            detectMsg = "WiFi de casa guardada: $ssid"
                                        } else {
                                            detectMsg = "No se pudo leer el SSID; se usará la prueba local."
                                        }
                                    } else {
                                        ssidPermission.launch(missing.toTypedArray())
                                    }
                                }) { Text("Detectar WiFi", fontSize = 11.sp) }
                            }
                            if (detectMsg.isNotBlank()) Text(detectMsg, color = KuaMuted, fontSize = 10.sp)
                            Spacer(Modifier.height(4.dp))
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                Text("WiFi: ${if (network.isWifi()) "sí" else "no"}", color = KuaDim, fontSize = 10.sp)
                                Text("VPN: ${if (network.isVpn()) "sí" else "no"}", color = KuaDim, fontSize = 10.sp)
                                Text("SSID: ${homeSsid.ifBlank { "—" }}", color = KuaDim, fontSize = 10.sp)
                            }
                        }
                    }
                    Spacer(Modifier.height(10.dp))
                    KuaField("IP local del deco", localHost, { localHost = it }, "192.168.1.149")
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Box(Modifier.weight(1f)) { KuaField("Puerto webif", webifPort, { webifPort = it.filter(Char::isDigit) }, "—", KeyboardType.Number) }
                        Box(Modifier.weight(1f)) { KuaField("Puerto vídeo", streamPort, { streamPort = it.filter(Char::isDigit) }, "—", KeyboardType.Number) }
                    }
                    KuaField("IP WAN o DDNS (fuera de casa)", wanHost, { wanHost = it }, "midominio.net")
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Box(Modifier.weight(1f)) { KuaField("Usuario webif", user, { user = it }, "opcional") }
                        Box(Modifier.weight(1f)) { KuaField("Contraseña", password, { password = it }, "••••••", password = true) }
                    }
                    Text("El puerto del webif lo defines tú en el deco; no es un estándar. Escribe también el puerto de vídeo que tengas configurado.", color = KuaDim, fontSize = 9.sp)
                    Text("Si usas un proxy HTTPS, escribe la dirección completa (https://…).", color = KuaDim, fontSize = 9.sp)
                    Spacer(Modifier.height(10.dp))
                    OutlinedButton(
                        onClick = {
                            testing = true
                            testMsg = "Probando…"
                            testOk = false
                            scope.launch {
                                val result = withContext(Dispatchers.IO) {
                                    runCatching {
                                        val conn = Resolver.resolve(profile, network.isVpn(), network.isWifi(), network.ssid())
                                        EnigmaClient(profile, conn).testConnection()
                                    }
                                }
                                testing = false
                                result.onSuccess { (info, list) ->
                                    bouquets = list
                                    if (list.isEmpty()) {
                                        testOk = false
                                        testMsg = "Conectado, pero el deco no devolvió ningún bouquet"
                                    } else {
                                        if (list.none { it.name.equals(bouquet, true) }) {
                                            bouquet = list.firstOrNull { it.name.contains("IPLUSHD", true) }?.name ?: list.first().name
                                        }
                                        testOk = true
                                        testMsg = "${info.model.ifBlank { "Deco" }} · ${list.size} bouquets disponibles"
                                    }
                                }.onFailure { testMsg = it.message ?: "No se pudo conectar"; testOk = false; bouquets = emptyList() }
                            }
                        },
                        enabled = !testing && canSave,
                        modifier = Modifier.fillMaxWidth()
                    ) { Text(if (testing) "Probando…" else "Probar conexión") }
                    Text(testMsg, color = if (testOk) KuaGreen else KuaRed, fontSize = 11.sp, modifier = Modifier.padding(top = 6.dp))
                    Spacer(Modifier.height(8.dp))
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("Bouquet de canales", color = KuaMuted, fontSize = 9.5.sp, fontWeight = FontWeight.SemiBold)
                        Spacer(Modifier.weight(1f))
                        TextButton(onClick = { refreshBouquets() }, enabled = canSave && !loadingBouquets) {
                            Text(if (loadingBouquets) "Cargando…" else "Actualizar lista", fontSize = 10.sp)
                        }
                    }
                    if (bouquetError.isNotBlank()) {
                        Text(bouquetError, color = KuaRed, fontSize = 9.5.sp, modifier = Modifier.padding(bottom = 3.dp))
                    }
                    if (bouquets.isEmpty()) {
                        Text(
                            if (loadingBouquets) "Leyendo bouquets del deco…" else "Completa host y puertos, o pulsa Actualizar lista.",
                            color = KuaDim, fontSize = 9.5.sp, modifier = Modifier.padding(top = 1.dp)
                        )
                    } else {
                        BouquetPicker(bouquets = bouquets, selected = bouquet, onSelect = { bouquet = it })
                    }
                    Spacer(Modifier.height(8.dp))
                    Button(
                        onClick = { onDone(profile) },
                        enabled = canSave,
                        modifier = Modifier.fillMaxWidth().height(48.dp)
                    ) { Text("Guardar y entrar") }
                    if (!portsOk) Text("Escribe los dos puertos de tu deco para continuar.", color = KuaAmber, fontSize = 10.sp)
                    Text("La app habla directamente con el deco. No hay servidor intermediario ni Docker.", color = KuaDim, fontSize = 9.sp, modifier = Modifier.padding(top = 8.dp))
                }
            }
        }
    }
}

@Composable
private fun BrandHeader() {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Surface(
            color = Color(0xFF123A3A), shape = RoundedCornerShape(16.dp),
            border = BorderStroke(1.dp, KuaAccent.copy(alpha = .4f)), modifier = Modifier.size(58.dp)
        ) {
            Box(contentAlignment = Alignment.Center) {
                Icon(Icons.Default.Tv, null, tint = KuaAccent, modifier = Modifier.size(34.dp))
            }
        }
        Spacer(Modifier.width(12.dp))
        Column {
            Text("KuaEnigma2 RS", fontSize = 20.sp, fontWeight = FontWeight.Bold)
            Text("ANDROID · CONEXIÓN DIRECTA", color = KuaMuted, fontSize = 9.sp, letterSpacing = 1.sp)
        }
    }
}

@Composable
private fun InfoCard(icon: ImageVector, tint: Color, title: String, sub: String) {
    Row(
        Modifier.fillMaxWidth().padding(vertical = 4.dp).clip(RoundedCornerShape(11.dp))
            .background(KuaPanel2).border(1.dp, KuaLine, RoundedCornerShape(11.dp)).padding(9.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Surface(color = tint.copy(alpha = .08f), shape = RoundedCornerShape(8.dp), border = BorderStroke(1.dp, tint.copy(alpha = .4f)), modifier = Modifier.size(30.dp)) {
            Box(contentAlignment = Alignment.Center) { Icon(icon, null, tint = tint, modifier = Modifier.size(17.dp)) }
        }
        Spacer(Modifier.width(9.dp))
        Column {
            Text(title, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
            Text(sub, color = KuaMuted, fontSize = 9.5.sp, lineHeight = 13.sp)
        }
    }
}

@Composable
private fun WarningCard(color: Color, text: String) {
    Row(
        Modifier.fillMaxWidth().padding(vertical = 4.dp).clip(RoundedCornerShape(11.dp))
            .background(color.copy(alpha = .07f)).border(1.dp, color.copy(alpha = .4f), RoundedCornerShape(11.dp)).padding(9.dp)
    ) {
        Icon(Icons.Default.Warning, null, tint = color, modifier = Modifier.size(17.dp))
        Spacer(Modifier.width(7.dp))
        Text(text, color = KuaText, fontSize = 9.8.sp, lineHeight = 14.sp)
    }
}

@Composable
private fun ModeChip(label: String, selected: Boolean, onClick: () -> Unit) {
    FilterChip(
        selected = selected,
        onClick = onClick,
        label = { Text(label, fontSize = 11.sp) },
        colors = FilterChipDefaults.filterChipColors(
            selectedContainerColor = KuaAccent.copy(alpha = .16f),
            selectedLabelColor = KuaAccent,
            labelColor = KuaMuted
        )
    )
}

@Composable
private fun KuaField(
    label: String,
    value: String,
    onChange: (String) -> Unit,
    placeholder: String = "",
    keyboard: KeyboardType = KeyboardType.Text,
    password: Boolean = false
) {
    Column(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
        Text(label, color = KuaMuted, fontSize = 9.5.sp, fontWeight = FontWeight.SemiBold)
        OutlinedTextField(
            value = value,
            onValueChange = onChange,
            placeholder = { Text(placeholder, color = KuaDim, fontSize = 12.sp) },
            singleLine = true,
            visualTransformation = if (password) PasswordVisualTransformation() else androidx.compose.ui.text.input.VisualTransformation.None,
            keyboardOptions = KeyboardOptions(keyboardType = keyboard),
            modifier = Modifier.fillMaxWidth().padding(top = 3.dp),
            textStyle = LocalTextStyle.current.copy(fontSize = 13.sp),
            colors = OutlinedTextFieldDefaults.colors(
                focusedBorderColor = KuaAccent,
                unfocusedBorderColor = KuaLine,
                focusedContainerColor = KuaPanel,
                unfocusedContainerColor = KuaPanel,
                focusedTextColor = KuaText,
                unfocusedTextColor = KuaText,
                cursorColor = KuaAccent
            )
        )
    }
}

@Composable
fun HomeScreen(profile: Profile, onEdit: () -> Unit) {
    val context = LocalContext.current
    val activity = context as? ComponentActivity
    val device = remember { deviceKind(context) }
    val landscape = LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE
    val scope = rememberCoroutineScope()
    val controller = remember { PlayerController(context) }
    val network = remember { NetworkInfo(context) }
    val prefs = remember { Prefs(context) }
    var favorites by remember { mutableStateOf(prefs.favorites()) }
    var favOnly by remember { mutableStateOf(false) }

    var connection by remember { mutableStateOf<Connection?>(null) }
    var client by remember { mutableStateOf<EnigmaClient?>(null) }
    var channels by remember { mutableStateOf<List<Channel>>(emptyList()) }
    var selected by remember { mutableStateOf<Channel?>(null) }
    var epg by remember { mutableStateOf<List<Programme>>(emptyList()) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var query by remember { mutableStateOf("") }
    var category by remember { mutableStateOf("") }
    var listFull by remember { mutableStateOf(false) }
    var showGuide by remember { mutableStateOf(false) }
    var showMultiEpg by remember { mutableStateOf(false) }
    var showAudio by remember { mutableStateOf(false) }
    var showSettings by remember { mutableStateOf(false) }
    var showRecordings by remember { mutableStateOf(false) }
    var immersive by remember { mutableStateOf(false) }

    fun load() {
        loading = true
        error = null
        scope.launch {
            val result = withContext(Dispatchers.IO) {
                runCatching {
                    val conn = Resolver.resolve(profile, network.isVpn(), network.isWifi(), network.ssid())
                    val c = EnigmaClient(profile, conn)
                    Triple(conn, c, c.channels())
                }
            }
            loading = false
            result.onSuccess { (conn, c, list) ->
                connection = conn
                client = c
                channels = list
                if (selected == null) selected = list.firstOrNull()
            }.onFailure { error = it.message ?: "No se pudo conectar con el deco" }
        }
    }

    LaunchedEffect(Unit) { load() }
    DisposableEffect(Unit) { onDispose { controller.release() } }
    LaunchedEffect(selected?.id, client) {
        val ch = selected ?: return@LaunchedEffect
        val c = client ?: return@LaunchedEffect
        val sid = ch.id.split(':').getOrNull(3)?.toIntOrNull(16)
        controller.play(c.streamUrls(ch.id), profile.user, profile.password, sid)
    }
    LaunchedEffect(selected?.id, client) {
        val ch = selected ?: return@LaunchedEffect
        val c = client ?: return@LaunchedEffect
        epg = withContext(Dispatchers.IO) { runCatching { c.epg(ch.id) }.getOrDefault(emptyList()) }
    }
    BackHandler(enabled = listFull || immersive) {
        if (immersive) { immersive = false } else listFull = false
    }

    val now = System.currentTimeMillis() / 1000
    val current = epg.firstOrNull { it.start <= now && it.end > now }
    val filtered = channels.filter { c ->
        (category.isBlank() || c.category == category) &&
            (!favOnly || favorites.contains(c.id)) &&
            (query.isBlank() || c.name.contains(query, true))
    }
    val categories = channels.map { it.category }.distinct().sorted()

    fun toggleImmersive() {
        val win = activity?.window ?: return
        val insets = WindowCompat.getInsetsController(win, win.decorView)
        immersive = !immersive
        if (immersive) {
            insets.hide(WindowInsetsCompat.Type.systemBars())
        } else {
            insets.show(WindowInsetsCompat.Type.systemBars())
        }
    }

    fun snapshot() {
        val file = controller.snapshot(context)
        if (file == null) {
            Toast.makeText(context, "No se pudo capturar la imagen", Toast.LENGTH_SHORT).show()
            return
        }
        val saved = saveSnapshot(context, file)
        Toast.makeText(context, if (saved) "Foto guardada en Pictures/KuaEnigma2RS" else "Foto guardada en ${file.absolutePath}", Toast.LENGTH_LONG).show()
    }

    fun recordCurrent() {
        val ch = selected ?: return
        val c = client ?: return
        val prog = current
        if (prog == null) {
            Toast.makeText(context, "No hay un programa en emisión", Toast.LENGTH_SHORT).show()
            return
        }
        scope.launch {
            val r = withContext(Dispatchers.IO) {
                runCatching { c.addTimer(ch.id, now, prog.end, prog.title, prog.desc) }
            }
            Toast.makeText(context, r.fold({ "Grabación programada: ${prog.title}" }, { "No se pudo: ${it.message}" }), Toast.LENGTH_LONG).show()
        }
    }

    Column(Modifier.fillMaxSize().background(KuaBg).statusBarsPadding()) {
        if (!immersive) {
            TopBar(
                profile = profile,
                connection = connection,
                device = device,
                onList = { listFull = !listFull },
                onSettings = { showSettings = true }
            )
        }
        when {
            immersive -> Box(Modifier.fillMaxSize().background(Color.Black)) {
                PlayerPane(
                    controller = controller, selected = selected, current = current,
                    modifier = Modifier.fillMaxSize(),
                    onError = { Toast.makeText(context, it, Toast.LENGTH_SHORT).show() }
                )
                IconButton(
                    onClick = { toggleImmersive() },
                    modifier = Modifier.align(Alignment.TopEnd).padding(12.dp)
                        .background(Color.Black.copy(alpha = .5f), RoundedCornerShape(50))
                ) { Icon(Icons.Default.FullscreenExit, "Salir de pantalla completa", tint = Color.White) }
            }
            loading -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { CircularProgressIndicator(color = KuaAccent) }
            error != null -> Column(Modifier.fillMaxSize().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
                Icon(Icons.Default.WifiOff, null, tint = KuaRed, modifier = Modifier.size(42.dp))
                Spacer(Modifier.height(10.dp))
                Text("No se pudo conectar con el deco", fontWeight = FontWeight.Bold)
                Text(error ?: "", color = KuaMuted, fontSize = 12.sp, modifier = Modifier.padding(top = 4.dp))
                Spacer(Modifier.height(14.dp))
                Button(onClick = { load() }) { Text("Reintentar") }
                TextButton(onClick = onEdit) { Text("Editar conexión") }
            }
            else -> {
                val showSide = device != DeviceKind.PHONE || !listFull
                if (device == DeviceKind.PHONE && listFull) {
                    ChannelPanel(
                        channels = filtered, allCount = channels.size, selected = selected,
                        query = query, onQuery = { query = it }, category = category, onCategory = { category = it },
                        favorites = favorites, favOnly = favOnly,
                        onFavOnly = { v -> favOnly = v },
                        onToggleFav = { ch -> favorites = if (favorites.contains(ch.id)) favorites - ch.id else favorites + ch.id; prefs.saveFavorites(favorites) },
                        categories = categories, tv = false, piconFor = { client?.piconUrl(it) ?: "" }, modifier = Modifier.fillMaxSize(),
                        onSelect = { selected = it; listFull = false }
                    )
                } else if (device == DeviceKind.PHONE && !landscape) {
                    Column(Modifier.fillMaxSize()) {
                        PlayerPane(
                            controller = controller, selected = selected, current = current,
                            modifier = Modifier.fillMaxWidth().aspectRatio(16f / 9f),
                            onError = { Toast.makeText(context, it, Toast.LENGTH_SHORT).show() }
                        )
                        NowBar(selected, current)
                        Deck(
                            compact = true,
                            onGuide = { showGuide = true },
                            onMulti = { showMultiEpg = true },
                            onAudio = { showAudio = true },
                            onRecord = { recordCurrent() },
                            onPhoto = { snapshot() },
                            onFull = { toggleImmersive() },
                            onList = { listFull = true }
                        )
                        ChannelPanel(
                            channels = filtered, allCount = channels.size, selected = selected,
                            query = query, onQuery = { query = it }, category = category, onCategory = { category = it },
                            favorites = favorites, favOnly = favOnly,
                            onFavOnly = { v -> favOnly = v },
                            onToggleFav = { ch -> favorites = if (favorites.contains(ch.id)) favorites - ch.id else favorites + ch.id; prefs.saveFavorites(favorites) },
                            categories = categories, tv = false, piconFor = { client?.piconUrl(it) ?: "" }, modifier = Modifier.weight(1f),
                            onSelect = { selected = it }
                        )
                    }
                } else {
                    Row(Modifier.fillMaxSize()) {
                        ChannelPanel(
                            channels = filtered, allCount = channels.size, selected = selected,
                            query = query, onQuery = { query = it }, category = category, onCategory = { category = it },
                            favorites = favorites, favOnly = favOnly,
                            onFavOnly = { v -> favOnly = v },
                            onToggleFav = { ch -> favorites = if (favorites.contains(ch.id)) favorites - ch.id else favorites + ch.id; prefs.saveFavorites(favorites) },
                            categories = categories, tv = device == DeviceKind.TV, piconFor = { client?.piconUrl(it) ?: "" },
                            modifier = Modifier.width(if (device == DeviceKind.TV) 320.dp else 280.dp).fillMaxHeight(),
                            onSelect = { selected = it }
                        )
                        Column(Modifier.weight(1f).fillMaxHeight()) {
                            PlayerPane(
                                controller = controller, selected = selected, current = current,
                                modifier = Modifier.weight(1f).fillMaxWidth(),
                                onError = { Toast.makeText(context, it, Toast.LENGTH_SHORT).show() }
                            )
                            NowBar(selected, current)
                            Deck(
                                compact = device != DeviceKind.TV,
                                onGuide = { showGuide = true },
                                onMulti = { showMultiEpg = true },
                                onAudio = { showAudio = true },
                                onRecord = { recordCurrent() },
                                onPhoto = { snapshot() },
                                onFull = { toggleImmersive() },
                                onList = { listFull = true }
                            )
                        }
                    }
                }
            }
        }
    }

    if (showMultiEpg && client != null) {
        MultiEpgDialog(client = client!!, channels = channels, onClose = { showMultiEpg = false })
    }
    if (showGuide && selected != null && client != null) {
        GuideDialog(
            client = client!!, channel = selected!!, epg = epg,
            onClose = { showGuide = false }
        )
    }
    if (showAudio) {
        AudioDialog(controller = controller, onClose = { showAudio = false })
    }
    if (showSettings) {
        SettingsDialog(
            profile = profile, connection = connection, selected = selected, client = client,
            onClose = { showSettings = false }, onEdit = { showSettings = false; onEdit() }, onReload = { load() }, onRecordings = { showSettings = false; showRecordings = true }
        )
    }
    if (showRecordings && client != null) {
        RecordingsDialog(client = client!!, controller = controller, profile = profile, onClose = { showRecordings = false })
    }
}

@Composable
private fun TopBar(
    profile: Profile,
    connection: Connection?,
    device: DeviceKind,
    onList: () -> Unit,
    onSettings: () -> Unit
) {
    Row(
        Modifier.fillMaxWidth().background(KuaPanel).border(BorderStroke(0.dp, Color.Transparent)).padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Icon(Icons.Default.Tv, null, tint = KuaAccent, modifier = Modifier.size(22.dp))
        Spacer(Modifier.width(8.dp))
        Text("KuaEnigma2 RS", fontWeight = FontWeight.Bold, fontSize = if (device == DeviceKind.TV) 18.sp else 14.sp)
        Spacer(Modifier.width(8.dp))
        Surface(color = if (connection?.local == true) KuaAccent.copy(alpha = .12f) else KuaBlue.copy(alpha = .12f), shape = RoundedCornerShape(999.dp), border = BorderStroke(1.dp, (if (connection?.local == true) KuaAccent else KuaBlue).copy(alpha = .4f))) {
            Text(
                if (connection?.local == true) "DIRECTO · LAN" else "DIRECTO · WAN",
                color = if (connection?.local == true) KuaAccent else KuaBlue,
                fontSize = if (device == DeviceKind.TV) 10.sp else 8.sp,
                fontWeight = FontWeight.Bold,
                modifier = Modifier.padding(horizontal = 7.dp, vertical = 3.dp)
            )
        }
        Spacer(Modifier.weight(1f))
        if (device == DeviceKind.PHONE) {
            IconButton(onClick = onList) { Icon(Icons.Default.List, null, tint = KuaMuted) }
        }
        IconButton(onClick = onSettings) { Icon(Icons.Default.Settings, null, tint = KuaMuted) }
    }
}

@Composable
private fun PlayerPane(
    controller: PlayerController,
    selected: Channel?,
    current: Programme?,
    modifier: Modifier,
    onError: (String) -> Unit
) {
    LaunchedEffect(controller) { controller.onError = onError }
    Box(modifier.background(Color.Black)) {
        AndroidView(
            factory = { ctx ->
                VLCVideoLayout(ctx).also { controller.attach(it) }
            },
            modifier = Modifier.fillMaxSize()
        )
        if (selected == null) {
            Column(Modifier.align(Alignment.Center), horizontalAlignment = Alignment.CenterHorizontally) {
                Icon(Icons.Default.Tv, null, tint = KuaDim, modifier = Modifier.size(42.dp))
                Text("Elige un canal de la lista", color = KuaMuted, fontSize = 12.sp)
            }
        }
    }
}

@Composable
private fun NowBar(channel: Channel?, current: Programme?) {
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 5.dp)
            .clip(RoundedCornerShape(9.dp)).background(KuaPanel2).border(1.dp, KuaLine, RoundedCornerShape(9.dp)).padding(7.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Surface(color = KuaAmber, shape = RoundedCornerShape(7.dp), modifier = Modifier.size(28.dp)) {
            Box(contentAlignment = Alignment.Center) { Text(channel?.name?.take(2)?.uppercase() ?: "--", color = Color(0xFF06121A), fontSize = 8.sp, fontWeight = FontWeight.Black) }
        }
        Spacer(Modifier.width(8.dp))
        Column(Modifier.weight(1f)) {
            Text(channel?.name ?: "Sin canal", fontSize = 11.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(current?.title ?: "Sin datos de guía", color = KuaMuted, fontSize = 8.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Surface(color = KuaGreen.copy(alpha = .1f), shape = RoundedCornerShape(4.dp), border = BorderStroke(1.dp, KuaGreen.copy(alpha = .4f))) {
            Text("DIRECTO", color = KuaGreen, fontSize = 7.sp, fontWeight = FontWeight.Black, modifier = Modifier.padding(horizontal = 5.dp, vertical = 2.dp))
        }
    }
}

@Composable
private fun Deck(
    compact: Boolean,
    onGuide: () -> Unit,
    onMulti: () -> Unit,
    onAudio: () -> Unit,
    onRecord: () -> Unit,
    onPhoto: () -> Unit,
    onFull: () -> Unit,
    onList: () -> Unit
) {
    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 6.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp)
    ) {
        DeckButton("Guía", Icons.Default.DateRange, KuaBlue, onGuide, compact)
        DeckButton("EPG", Icons.Default.GridView, KuaViolet, onMulti, compact)
        DeckButton("Audio", Icons.Default.VolumeUp, KuaAmber, onAudio, compact)
        DeckButton("Grabar", Icons.Default.FiberManualRecord, KuaRed, onRecord, compact)
        DeckButton("Foto", Icons.Default.PhotoCamera, KuaLime, onPhoto, compact)
        DeckButton("Pantalla", Icons.Default.Fullscreen, KuaGreen, onFull, compact)
        DeckButton("Lista", Icons.Default.List, KuaIndigo, onList, compact)
    }
}

@Composable
private fun DeckButton(label: String, icon: ImageVector, color: Color, onClick: () -> Unit, compact: Boolean) {
    Column(
        Modifier.width(if (compact) 58.dp else 82.dp).clip(RoundedCornerShape(10.dp)).clickable(onClick = onClick).padding(4.dp),
        horizontalAlignment = Alignment.CenterHorizontally
    ) {
        Surface(color = color.copy(alpha = .09f), shape = RoundedCornerShape(9.dp), border = BorderStroke(1.dp, color.copy(alpha = .45f)), modifier = Modifier.size(if (compact) 32.dp else 38.dp)) {
            Box(contentAlignment = Alignment.Center) { Icon(icon, null, tint = color, modifier = Modifier.size(if (compact) 17.dp else 21.dp)) }
        }
        Text(label, color = KuaMuted, fontSize = if (compact) 7.5.sp else 9.sp, maxLines = 1)
    }
}

@Composable
private fun ChannelPanel(
    channels: List<Channel>,
    allCount: Int,
    selected: Channel?,
    query: String,
    onQuery: (String) -> Unit,
    category: String,
    onCategory: (String) -> Unit,
    favorites: Set<String>,
    favOnly: Boolean,
    onFavOnly: (Boolean) -> Unit,
    onToggleFav: (Channel) -> Unit,
    categories: List<String>,
    tv: Boolean,
    piconFor: (Channel) -> String,
    modifier: Modifier,
    onSelect: (Channel) -> Unit
) {
    Column(modifier.background(KuaPanel)) {
        Text(
            "CANALES · $allCount",
            color = KuaDim, fontSize = 9.sp, fontWeight = FontWeight.Bold, letterSpacing = 1.sp,
            modifier = Modifier.padding(start = 12.dp, top = 10.dp, bottom = 4.dp)
        )
        OutlinedTextField(
            value = query, onValueChange = onQuery,
            placeholder = { Text("Buscar canal…", color = KuaDim, fontSize = 12.sp) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp),
            textStyle = LocalTextStyle.current.copy(fontSize = 12.sp),
            colors = OutlinedTextFieldDefaults.colors(focusedBorderColor = KuaAccent, unfocusedBorderColor = KuaLine, focusedContainerColor = KuaBg, unfocusedContainerColor = KuaBg, focusedTextColor = KuaText, unfocusedTextColor = KuaText, cursorColor = KuaAccent)
        )
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            ModeChip("Todas", category.isBlank()) { onCategory("") }
            ModeChip("★ Favoritos", favOnly) { onFavOnly(!favOnly) }
            categories.take(12).forEach { cat -> ModeChip(cat, category == cat) { onCategory(cat) } }
        }
        LazyColumn(Modifier.weight(1f).fillMaxWidth()) {
            items(channels, key = { it.id }) { channel ->
                val isSelected = selected?.id == channel.id
                var focused by remember { mutableStateOf(false) }
                val focusRequester = remember { FocusRequester() }
                Row(
                    Modifier.fillMaxWidth()
                        .then(if (isSelected) Modifier.background(KuaAccent.copy(alpha = .1f)) else Modifier)
                        .then(if (focused || isSelected) Modifier.border(1.dp, KuaAccent.copy(alpha = .5f)) else Modifier)
                        .clickable { onSelect(channel) }
                        .onFocusChanged { focused = it.isFocused }
                        .focusable()
                        .focusRequester(focusRequester)
                        .padding(horizontal = 10.dp, vertical = if (tv) 9.dp else 6.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text((channels.indexOf(channel) + 1).toString(), color = KuaDim, fontSize = if (tv) 10.sp else 8.sp, modifier = Modifier.width(22.dp))
                    AsyncImage(
                        model = piconFor(channel),
                        contentDescription = null,
                        contentScale = ContentScale.Fit,
                        modifier = Modifier.size(if (tv) 34.dp else 28.dp).clip(RoundedCornerShape(6.dp)).background(KuaPanel2)
                    )
                    Spacer(Modifier.width(8.dp))
                    Column(Modifier.weight(1f)) {
                        Text(channel.name, fontSize = if (tv) 14.sp else 11.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(channel.category, color = KuaMuted, fontSize = if (tv) 9.sp else 7.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    IconButton(onClick = { onToggleFav(channel) }, modifier = Modifier.size(30.dp)) {
                        Icon(
                            if (favorites.contains(channel.id)) Icons.Default.Star else Icons.Default.StarBorder,
                            contentDescription = if (favorites.contains(channel.id)) "Quitar de favoritos" else "Añadir a favoritos",
                            tint = if (favorites.contains(channel.id)) KuaAmber else KuaDim,
                            modifier = Modifier.size(16.dp)
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun MultiEpgDialog(client: EnigmaClient, channels: List<Channel>, onClose: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var guide by remember { mutableStateOf<EpgData?>(null) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var reload by remember { mutableIntStateOf(0) }
    var timers by remember { mutableStateOf<List<TimerInfo>>(emptyList()) }
    var timersVersion by remember { mutableIntStateOf(0) }
    var dayOffset by remember { mutableIntStateOf(0) }
    var band by remember { mutableIntStateOf(currentBand()) }
    var detail by remember { mutableStateOf<Pair<Channel, Programme>?>(null) }

    LaunchedEffect(reload) {
        loading = true
        error = null
        val result = withContext(Dispatchers.IO) { runCatching { KoalaEpg.load(force = reload > 0) } }
        loading = false
        result.onSuccess { guide = it }.onFailure { error = it.message ?: "No se pudo descargar la guía" }
    }
    LaunchedEffect(timersVersion) {
        timers = withContext(Dispatchers.IO) { runCatching { client.timers() }.getOrDefault(emptyList()) }
    }

    val locale = Locale("es", "ES")
    val days = (0..6).map { LocalDate.now().plusDays(it.toLong()) }
    val day = days[dayOffset.coerceIn(0, 6)]
    val bands = listOf(
        "Todo" to (0 to 24),
        "Mañana" to (6 to 12),
        "Tarde" to (12 to 18),
        "Noche" to (18 to 24),
        "Madrugada" to (0 to 6)
    )
    val bandRange = bands[band.coerceIn(0, bands.lastIndex)].second
    val dayStart = day.atStartOfDay(ZoneId.systemDefault()).toEpochSecond()
    val from = dayStart + bandRange.first * 3600L
    val to = dayStart + bandRange.second * 3600L
    val now = System.currentTimeMillis() / 1000

    fun programmesOf(channel: Channel): List<Programme> {
        val data = guide ?: return emptyList()
        val list = data.byRef[channel.id] ?: data.byName[KoalaEpg.normalize(channel.name)].orEmpty()
        return list.filter { it.end > from && it.start < to }
    }

    val rows = channels.mapNotNull { channel ->
        val items = programmesOf(channel)
        if (items.isEmpty()) null else channel to items
    }

    Dialog(onDismissRequest = onClose, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(color = KuaBg, contentColor = KuaText, modifier = Modifier.fillMaxSize()) {
            Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().padding(12.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Default.GridView, null, tint = KuaViolet, modifier = Modifier.size(22.dp))
                    Spacer(Modifier.width(8.dp))
                    Column(Modifier.weight(1f)) {
                        Text("EPG Múltiple", fontWeight = FontWeight.Bold, fontSize = 18.sp)
                        Text(
                            day.format(DateTimeFormatter.ofPattern("EEEE d MMM", locale)) + " · " +
                                if (bandRange.first == 0 && bandRange.second == 24) "todo el día"
                                else "%02d:00–%02d:00".format(bandRange.first, bandRange.second),
                            color = KuaMuted, fontSize = 10.sp
                        )
                    }
                    IconButton(onClick = onClose) { Icon(Icons.Default.Close, null, tint = KuaMuted) }
                }

                Row(
                    Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(4.dp)
                ) {
                    days.forEachIndexed { index, d ->
                        FilterChip(
                            selected = dayOffset == index,
                            onClick = { dayOffset = index },
                            label = {
                                Column {
                                    Text(
                                        if (index == 0) "Hoy" else d.dayOfWeek.getDisplayName(TextStyle.SHORT, locale),
                                        fontSize = 10.sp, fontWeight = FontWeight.Bold
                                    )
                                    Text(d.format(DateTimeFormatter.ofPattern("d MMM", locale)), fontSize = 8.sp)
                                }
                            },
                            colors = FilterChipDefaults.filterChipColors(
                                selectedContainerColor = KuaAccent.copy(alpha = .16f),
                                selectedLabelColor = KuaAccent,
                                labelColor = KuaMuted
                            )
                        )
                    }
                }

                Row(
                    Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    bands.forEachIndexed { index, pair ->
                        FilterChip(
                            selected = band == index,
                            onClick = { band = index },
                            label = { Text(pair.first, fontSize = 10.sp) },
                            colors = FilterChipDefaults.filterChipColors(
                                selectedContainerColor = KuaIndigo.copy(alpha = .18f),
                                selectedLabelColor = KuaIndigo,
                                labelColor = KuaMuted
                            )
                        )
                    }
                    TextButton(onClick = {
                        dayOffset = 0
                        band = currentBand()
                    }) { Text("Ahora", color = KuaAccent, fontSize = 10.sp) }
                    Spacer(Modifier.weight(1f))
                    TextButton(onClick = { reload++ }) { Text("Actualizar", color = KuaMuted, fontSize = 10.sp) }
                }

                when {
                    loading -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        Column(horizontalAlignment = Alignment.CenterHorizontally) {
                            CircularProgressIndicator(color = KuaAccent)
                            Spacer(Modifier.height(8.dp))
                            Text("Descargando la guía de 7 días…", color = KuaMuted, fontSize = 11.sp)
                        }
                    }
                    error != null -> Column(Modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
                        Icon(Icons.Default.Warning, null, tint = KuaAmber, modifier = Modifier.size(30.dp))
                        Text("No se pudo cargar la EPG", fontWeight = FontWeight.Bold, modifier = Modifier.padding(top = 6.dp))
                        Text(error ?: "", color = KuaMuted, fontSize = 11.sp, modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp))
                        Button(onClick = { reload++ }) { Text("Reintentar") }
                    }
                    rows.isEmpty() -> Text(
                        "No hay programación para ${day.format(DateTimeFormatter.ofPattern("EEEE d MMM", locale))} en esta franja.",
                        color = KuaMuted, fontSize = 12.sp, modifier = Modifier.padding(20.dp)
                    )
                    else -> LazyColumn(Modifier.fillMaxSize()) {
                        items(rows, key = { it.first.id }) { (channel, programmes) ->
                            Column(Modifier.fillMaxWidth().padding(vertical = 7.dp)) {
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    AsyncImage(
                                        model = client.piconUrl(channel),
                                        contentDescription = null,
                                        contentScale = ContentScale.Fit,
                                        modifier = Modifier.size(26.dp).clip(RoundedCornerShape(6.dp)).background(KuaPanel2)
                                    )
                                    Spacer(Modifier.width(7.dp))
                                    Text(channel.name, fontWeight = FontWeight.SemiBold, fontSize = 12.5.sp, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    Text(channel.category, color = KuaMuted, fontSize = 8.5.sp, maxLines = 1)
                                }
                                Spacer(Modifier.height(5.dp))
                                Row(
                                    Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                                    horizontalArrangement = Arrangement.spacedBy(5.dp)
                                ) {
                                    programmes.take(12).forEach { prog ->
                                        val scheduled = timers.any { it.reference == channel.id && kotlin.math.abs(it.begin - prog.start) <= 90 }
                                        Column(
                                            Modifier.width(190.dp).heightIn(min = 92.dp)
                                                .clip(RoundedCornerShape(8.dp))
                                                .background(if (prog.end <= now) KuaPanel2.copy(alpha = .55f) else KuaPanel2)
                                                .border(1.dp, if (scheduled) KuaRed.copy(alpha = .6f) else KuaLine, RoundedCornerShape(8.dp))
                                                .clickable { detail = channel to prog }
                                                .padding(horizontal = 8.dp, vertical = 7.dp)
                                        ) {
                                            Row(verticalAlignment = Alignment.CenterVertically) {
                                                Text(formatTime(prog.start) + "–" + formatTime(prog.end), color = KuaDim, fontSize = 8.5.sp, modifier = Modifier.weight(1f))
                                                if (scheduled) Text("●", color = KuaRed, fontSize = 8.sp)
                                            }
                                            Spacer(Modifier.height(3.dp))
                                            Text(
                                                prog.title,
                                                color = KuaText,
                                                fontSize = 12.sp,
                                                lineHeight = 15.sp,
                                                fontWeight = FontWeight.SemiBold,
                                                maxLines = 3,
                                                overflow = TextOverflow.Ellipsis
                                            )
                                        }
                                    }
                                }
                            }
                            HorizontalDivider(color = KuaLine.copy(alpha = .35f))
                        }
                    }
                }
            }
        }
    }

    detail?.let { (channel, prog) ->
        val timer = timers.firstOrNull { it.reference == channel.id && kotlin.math.abs(it.begin - prog.start) <= 90 }
        EpgProgrammeDialog(
            client = client, channel = channel, programme = prog, timer = timer,
            onClose = { detail = null },
            onChanged = { timersVersion++; detail = null }
        )
    }
}

private fun currentBand(): Int {
    val hour = LocalDateTime.now().hour
    return when (hour) {
        in 6..11 -> 1
        in 12..17 -> 2
        in 18..23 -> 3
        else -> 4
    }
}

@Composable
private fun EpgProgrammeDialog(
    client: EnigmaClient,
    channel: Channel,
    programme: Programme,
    timer: TimerInfo?,
    onClose: () -> Unit,
    onChanged: () -> Unit
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val now = System.currentTimeMillis() / 1000
    Dialog(onDismissRequest = onClose) {
        Surface(color = KuaPanel, contentColor = KuaText, shape = RoundedCornerShape(16.dp), border = BorderStroke(1.dp, KuaLine)) {
            Column(Modifier.padding(16.dp).widthIn(max = 420.dp)) {
                Text("${channel.name} · ${formatTime(programme.start)}–${formatTime(programme.end)}", color = KuaMuted, fontSize = 10.sp)
                Text(programme.title, fontWeight = FontWeight.Bold, fontSize = 15.sp, modifier = Modifier.padding(top = 3.dp))
                Text(programme.desc.ifBlank { "Sin descripción." }, color = KuaMuted, fontSize = 11.sp, lineHeight = 15.sp, modifier = Modifier.heightIn(max = 130.dp).verticalScroll(rememberScrollState()).padding(top = 6.dp))
                Spacer(Modifier.height(12.dp))
                if (timer != null) {
                    Button(
                        onClick = {
                            scope.launch {
                                val r = withContext(Dispatchers.IO) { runCatching { client.deleteTimer(timer.reference, timer.begin, timer.end) } }
                                Toast.makeText(context, r.fold({ "Grabación desprogramada" }, { "No se pudo: ${it.message}" }), Toast.LENGTH_SHORT).show()
                                onChanged()
                            }
                        },
                        colors = ButtonDefaults.buttonColors(containerColor = KuaRed.copy(alpha = .2f), contentColor = KuaRed)
                    ) { Text("Quitar grabación") }
                } else if (programme.start > now) {
                    Button(onClick = {
                        scope.launch {
                            val r = withContext(Dispatchers.IO) { runCatching { client.addTimer(channel.id, programme.start, programme.end, programme.title, programme.desc) } }
                            Toast.makeText(context, r.fold({ "Grabación programada" }, { "No se pudo: ${it.message}" }), Toast.LENGTH_SHORT).show()
                            if (r.isSuccess) onChanged()
                        }
                    }) { Text("Programar grabación") }
                } else {
                    Text("Ya ha empezado: no se puede programar.", color = KuaAmber, fontSize = 11.sp)
                }
                TextButton(onClick = onClose) { Text("Cerrar", color = KuaMuted) }
            }
        }
    }
}

@Composable
private fun GuideDialog(client: EnigmaClient, channel: Channel, epg: List<Programme>, onClose: () -> Unit) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var timers by remember { mutableStateOf<List<TimerInfo>>(emptyList()) }
    var version by remember { mutableIntStateOf(0) }
    LaunchedEffect(version) {
        timers = withContext(Dispatchers.IO) { runCatching { client.timers() }.getOrDefault(emptyList()) }
    }
    val now = System.currentTimeMillis() / 1000
    Dialog(onDismissRequest = onClose) {
        Surface(color = KuaPanel, contentColor = KuaText, shape = RoundedCornerShape(16.dp), border = BorderStroke(1.dp, KuaLine), modifier = Modifier.fillMaxWidth().heightIn(max = 620.dp)) {
            Column(Modifier.padding(14.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Programación · ${channel.name}", fontWeight = FontWeight.Bold, fontSize = 15.sp, modifier = Modifier.weight(1f))
                    IconButton(onClick = onClose) { Icon(Icons.Default.Close, null, tint = KuaMuted) }
                }
                if (epg.isEmpty()) {
                    Text("Sin datos de guía para este canal.", color = KuaMuted, fontSize = 12.sp, modifier = Modifier.padding(12.dp))
                } else {
                    LazyColumn(Modifier.weight(1f)) {
                        items(epg) { prog ->
                            val started = prog.start <= now
                            val scheduled = timers.firstOrNull { it.reference == channel.id && kotlin.math.abs(it.begin - prog.start) <= 90 }
                            Column(Modifier.fillMaxWidth().padding(vertical = 6.dp)) {
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Text(formatTime(prog.start), color = KuaDim, fontSize = 10.sp, modifier = Modifier.width(48.dp))
                                    Text(prog.title, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    if (scheduled != null) {
                                        TextButton(onClick = {
                                            scope.launch {
                                                val r = withContext(Dispatchers.IO) { runCatching { client.deleteTimer(scheduled.reference, scheduled.begin, scheduled.end) } }
                                                Toast.makeText(context, r.fold({ "Grabación desprogramada" }, { "No se pudo: ${it.message}" }), Toast.LENGTH_SHORT).show()
                                                version++
                                            }
                                        }) { Text("Quitar", color = KuaRed, fontSize = 9.sp) }
                                    } else if (!started) {
                                        TextButton(onClick = {
                                            scope.launch {
                                                val r = withContext(Dispatchers.IO) {
                                                    runCatching { client.addTimer(channel.id, prog.start, prog.end, prog.title, prog.desc) }
                                                }
                                                Toast.makeText(context, r.fold({ "Grabación programada" }, { "No se pudo: ${it.message}" }), Toast.LENGTH_SHORT).show()
                                                version++
                                            }
                                        }) { Text("Grabar", color = KuaAccent, fontSize = 9.sp) }
                                    }
                                }
                                Text("${formatTime(prog.start)}–${formatTime(prog.end)}", color = KuaDim, fontSize = 8.5.sp)
                                Text(prog.desc, color = KuaMuted, fontSize = 9.5.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
                            }
                            HorizontalDivider(color = KuaLine.copy(alpha = .4f))
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun AudioDialog(controller: PlayerController, onClose: () -> Unit) {
    val tracks = remember { controller.audioTracks() }
    Dialog(onDismissRequest = onClose) {
        Surface(color = KuaPanel, contentColor = KuaText, shape = RoundedCornerShape(16.dp), border = BorderStroke(1.dp, KuaLine)) {
            Column(Modifier.padding(16.dp)) {
                Text("Pista de audio", fontWeight = FontWeight.Bold, fontSize = 15.sp)
                Spacer(Modifier.height(8.dp))
                if (tracks.isEmpty()) {
                    Text("El deco aún no ha entregado las pistas. Espera unos segundos y vuelve a abrir.", color = KuaMuted, fontSize = 11.sp)
                } else {
                    tracks.forEach { (id, name) ->
                        TextButton(onClick = { controller.setAudioTrack(id); onClose() }, Modifier.fillMaxWidth()) {
                            Text(name, color = KuaText, fontSize = 12.sp)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun SettingsDialog(
    profile: Profile,
    connection: Connection?,
    selected: Channel?,
    client: EnigmaClient?,
    onClose: () -> Unit,
    onEdit: () -> Unit,
    onReload: () -> Unit,
    onRecordings: () -> Unit
) {
    val context = LocalContext.current
    Dialog(onDismissRequest = onClose) {
        Surface(color = KuaPanel, contentColor = KuaText, shape = RoundedCornerShape(16.dp), border = BorderStroke(1.dp, KuaLine)) {
            Column(Modifier.padding(18.dp)) {
                Text("Ajustes", fontWeight = FontWeight.Bold, fontSize = 16.sp)
                Spacer(Modifier.height(6.dp))
                Text("Conexión: ${if (connection?.local == true) "LAN" else "WAN"}", color = KuaMuted, fontSize = 11.sp)
                Text(connection?.base ?: "—", color = KuaDim, fontSize = 10.sp)
                Text("Bouquet: ${profile.bouquet}", color = KuaDim, fontSize = 10.sp)
                Spacer(Modifier.height(12.dp))
                Button(onClick = onEdit, Modifier.fillMaxWidth()) { Text("Editar conexión") }
                OutlinedButton(onClick = onReload, Modifier.fillMaxWidth().padding(top = 6.dp)) { Text("Recargar canales") }
                OutlinedButton(onClick = onRecordings, Modifier.fillMaxWidth().padding(top = 6.dp)) { Text("Grabaciones del deco") }
                if (selected != null && client != null) {
                    OutlinedButton(onClick = {
                        val url = client.streamUrls(selected.id).first()
                        val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url)).setDataAndType(Uri.parse(url), "video/mp2t")
                        runCatching { context.startActivity(Intent.createChooser(intent, "Abrir en VLC")) }
                    }, Modifier.fillMaxWidth().padding(top = 6.dp)) { Text("Abrir en VLC") }
                }
                Spacer(Modifier.height(8.dp))
                Text("KuaEnigma2 RS para Android · sin servidor ni Docker", color = KuaDim, fontSize = 9.sp)
                TextButton(onClick = onClose, Modifier.align(Alignment.End)) { Text("Cerrar") }
            }
        }
    }
}

@Composable
private fun RecordingsDialog(client: EnigmaClient, controller: PlayerController, profile: Profile, onClose: () -> Unit) {
    val context = LocalContext.current
    var page by remember { mutableStateOf<MoviesPage?>(null) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) {
        val r = withContext(Dispatchers.IO) { runCatching { client.movies("") } }
        loading = false
        r.onSuccess { page = it }.onFailure { error = it.message }
    }
    Dialog(onDismissRequest = onClose) {
        Surface(color = KuaPanel, contentColor = KuaText, shape = RoundedCornerShape(16.dp), border = BorderStroke(1.dp, KuaLine), modifier = Modifier.fillMaxWidth().heightIn(max = 600.dp)) {
            Column(Modifier.padding(14.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Grabaciones del deco", fontWeight = FontWeight.Bold, fontSize = 15.sp, modifier = Modifier.weight(1f))
                    IconButton(onClick = onClose) { Icon(Icons.Default.Close, null, tint = KuaMuted) }
                }
                when {
                    loading -> Box(Modifier.fillMaxWidth().padding(20.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator(color = KuaAccent) }
                    error != null -> Text("No se pudieron leer: ${error}", color = KuaRed, fontSize = 11.sp)
                    page?.movies?.isEmpty() != false -> Text("No hay grabaciones en la carpeta raíz.", color = KuaMuted, fontSize = 11.sp)
                    else -> LazyColumn(Modifier.weight(1f)) {
                        items(page!!.movies) { movie ->
                            Column(Modifier.fillMaxWidth().clickable {
                                controller.play(listOf(client.recordingUrl(movie.reference)), profile.user, profile.password)
                                Toast.makeText(context, "Reproduciendo ${movie.title}", Toast.LENGTH_SHORT).show()
                                onClose()
                            }.padding(vertical = 7.dp)) {
                                Text(movie.title, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text("${movie.service} · ${movie.length} · ${movie.time}", color = KuaDim, fontSize = 9.sp)
                            }
                            HorizontalDivider(color = KuaLine.copy(alpha = .4f))
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun BouquetPicker(bouquets: List<BouquetInfo>, selected: String, onSelect: (String) -> Unit) {
    var expanded by remember { mutableStateOf(false) }
    val current = bouquets.firstOrNull { it.name == selected }
    Box(Modifier.fillMaxWidth().padding(top = 3.dp)) {
        OutlinedButton(onClick = { expanded = true }, modifier = Modifier.fillMaxWidth()) {
            Text(
                current?.let { "${it.name} · ${it.count} canales" } ?: "Elige bouquet",
                fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f)
            )
            Icon(Icons.Default.ArrowDropDown, null, tint = KuaMuted)
        }
        DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }, modifier = Modifier.heightIn(max = 420.dp)) {
            bouquets.forEach { b ->
                DropdownMenuItem(
                    text = { Text("${b.name} · ${b.count} canales", fontSize = 12.sp) },
                    onClick = { onSelect(b.name); expanded = false }
                )
            }
        }
    }
}

private fun formatTime(epoch: Long): String =
    SimpleDateFormat("HH:mm", Locale.getDefault()).format(Date(epoch * 1000))

private fun saveSnapshot(context: Context, file: java.io.File): Boolean {
    if (Build.VERSION.SDK_INT < 29) return false
    return runCatching {
        val values = android.content.ContentValues().apply {
            put(android.provider.MediaStore.Images.Media.DISPLAY_NAME, file.name)
            put(android.provider.MediaStore.Images.Media.MIME_TYPE, "image/png")
            put(android.provider.MediaStore.Images.Media.RELATIVE_PATH, "Pictures/KuaEnigma2RS")
        }
        val uri = context.contentResolver.insert(android.provider.MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values) ?: return false
        context.contentResolver.openOutputStream(uri)?.use { out -> file.inputStream().use { it.copyTo(out) } }
        true
    }.getOrDefault(false)
}
