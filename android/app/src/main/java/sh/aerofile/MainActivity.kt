package sh.aerofile

import android.app.NativeActivity
import android.app.AlertDialog
import android.content.ClipData
import android.content.ClipboardManager
import android.widget.EditText
import android.view.WindowInsets
import android.view.WindowManager
import androidx.core.view.WindowCompat
import android.webkit.MimeTypeMap
import android.app.job.JobInfo
import android.app.job.JobScheduler
import android.content.ComponentName
import android.content.Intent
import android.content.res.Configuration
import android.database.ContentObserver
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.Uri
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.os.Process
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import android.provider.Settings
import android.util.TypedValue
import android.window.OnBackInvokedDispatcher
import com.journeyapps.barcodescanner.ScanOptions
import org.json.JSONArray
import java.io.File
import java.io.InputStream
import java.security.MessageDigest
import java.util.concurrent.Executors

class MainActivity : NativeActivity() {
    companion object {
        init { System.loadLibrary("aerofile") }
        private var sweptSources = false
    }
    private external fun event(kind: String, value: String)
    private val nsd by lazy { getSystemService(NsdManager::class.java) }
    private val net by lazy { getSystemService(ConnectivityManager::class.java) }
    private var registration: NsdManager.RegistrationListener? = null
    private var discovery: NsdManager.DiscoveryListener? = null
    private val resolved = mutableMapOf<String, NsdManager.ServiceInfoCallback>()
    private var watching = false
    private var ready = false
    private val sources = Executors.newSingleThreadExecutor()
    private var destinationCode: String? = null
    private val batchLimit = 256
    private val motionPreference = object : ContentObserver(Handler(Looper.getMainLooper())) {
        override fun onChange(selfChange: Boolean) = publishMotionPreference()
    }
    private fun publishMotionPreference() {
        val scale = Settings.Global.getFloat(contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f)
        event("animations", (scale > 0f).toString())
    }
    private val network = object : ConnectivityManager.NetworkCallback() {
        override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
            event("meter", (!caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)).toString())
        }
    }
    fun dataRoot(arg: String) = File(filesDir, "AeroFile").absolutePath
    private fun ui(action: () -> Unit): String {
        runOnUiThread { runCatching(action).onFailure { event("error", it.localizedMessage ?: "Android operation failed") } }
        return ""
    }
    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        // A new process has an empty selection, so no copy from an earlier one is in use.
        // Once per process, so a second onCreate in the same one cannot sweep copies in use.
        // Queued here so it runs before anything stage() copies.
        if (!sweptSources) {
            sweptSources = true
            sources.execute {
                cacheDir.listFiles { file -> file.name.startsWith("source-") }?.forEach { it.deleteRecursively() }
            }
        }
        window.addFlags(WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS)
        WindowCompat.setDecorFitsSystemWindows(window, false)
        window.decorView.setOnApplyWindowInsetsListener { view, insets ->
            val safe = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
            event("insets", "${safe.left} ${safe.top} ${safe.right} ${safe.bottom}")
            view.onApplyWindowInsets(insets)
        }
        window.decorView.requestApplyInsets()
        sendFontSizes()
        contentResolver.registerContentObserver(
            Settings.Global.getUriFor(Settings.Global.ANIMATOR_DURATION_SCALE),
            false,
            motionPreference,
        )
        publishMotionPreference()
        // winit marks Back as handled, so Android's default never runs. Never finish() here: the
        // native event loop does not exit when the Activity is destroyed, which hangs the app.
        onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT) {
            moveTaskToBack(true)
        }
    }
    // The manifest keeps this Activity alive across a font size change, so read the new sizes here.
    override fun onConfigurationChanged(config: Configuration) {
        super.onConfigurationChanged(config)
        sendFontSizes()
    }
    private fun sendFontSizes() {
        val metrics = resources.displayMetrics
        // The range matches FONT_SIZES in the native code.
        event("fontSizes", (8..32).joinToString(" ") { sp ->
            (TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, sp.toFloat(), metrics) / metrics.density).toString()
        })
    }
    override fun onNewIntent(intent: Intent) { super.onNewIntent(intent); setIntent(intent); if (ready) consumeIntent() }
    private fun consumeIntent() {
        val shared = intent.getParcelableExtra(ShareActivity.SHARED, Intent::class.java) ?: return
        intent.removeExtra(ShareActivity.SHARED)
        when (shared.action) {
            Intent.ACTION_SEND -> {
                val stream = shared.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
                if (stream != null) stage(listOf(stream))
                else shared.getStringExtra(Intent.EXTRA_TEXT)?.let { event("link", it) }
            }
            Intent.ACTION_SEND_MULTIPLE -> {
                val streams = shared.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
                stage(streams.orEmpty().ifEmpty { selectionUris(shared) })
            }
        }
    }

    private fun selectionUris(data: Intent): List<Uri> = buildList {
        data.data?.let(::add)
        data.clipData?.let { clip ->
            for (index in 0 until clip.itemCount) clip.getItemAt(index).uri?.let(::add)
        }
    }

    private fun stage(uris: List<Uri>) {
        val distinct = uris.filter { it.scheme == "content" }.distinct()
        if (distinct.isEmpty()) {
            event("error", "No readable files were selected")
            return
        }
        sources.execute {
            val paths = mutableListOf<String>()
            var failed = 0
            for (uri in distinct.take(batchLimit)) {
                var dir: File? = null
                runCatching {
                    val rawName = contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
                        if (it.moveToFirst()) it.getString(0) else null
                    }
                    val name = rawName?.substringAfterLast('/')?.filterNot { it.isISOControl() || it == '\\' }
                        ?.takeUnless { it.isBlank() || it == "." || it == ".." || it.toByteArray().size > 255 }
                        ?: "shared-file"
                    val destination = File(cacheDir, "source-" + java.util.UUID.randomUUID())
                    dir = destination
                    check(destination.mkdir())
                    val file = File(destination, name)
                    requireNotNull(contentResolver.openInputStream(uri)).use { input ->
                        file.outputStream().use { output -> input.copyTo(output, 64 * 1024) }
                    }
                    paths.add(file.absolutePath)
                }.onFailure {
                    dir?.deleteRecursively()
                    failed++
                }
            }
            if (paths.isNotEmpty()) event("files", JSONArray(paths).toString())
            if (failed > 0 || distinct.size > batchLimit) {
                event("error", "Added ${paths.size} files. ${failed + (distinct.size - batchLimit).coerceAtLeast(0)} could not be added.")
            }
        }
    }
    fun deviceName(arg: String) = Build.MODEL

    fun copyInvitation(value: String) = ui {
        getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("AeroFile", value))
    }

    fun shareInvitation(link: String) = ui {
        val share = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, link)
        startActivity(Intent.createChooser(share, null))
    }
    fun editTarget(current: String) = ui {
        val input = EditText(this).apply {
            isSingleLine = true
            hint = "IP:port or invitation link"
            setText(current)
            setSelectAllOnFocus(true)
        }
        val dialog = AlertDialog.Builder(this).setTitle("Address or invitation").setView(input)
            .setPositiveButton("Done") { _, _ -> event("link", input.text.toString()) }
            .setNegativeButton("Cancel", null).create()
        input.requestFocus()
        dialog.window?.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE)
        dialog.show()
    }
    fun pickFile(arg: String) = ui {
        startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true), 1)
    }
    fun scanCode(arg: String) = ui {
        startActivityForResult(ScanOptions().setDesiredBarcodeFormats(ScanOptions.QR_CODE).setPrompt("Scan AeroFile pairing QR").createScanIntent(this), 3)
    }
    fun pickDestination(args: String) = ui {
        val selection = JSONArray(args)
        val name = selection.getString(0)
        val code = selection.getString(1)
        val batch = selection.getBoolean(2)
        check(destinationCode == null) { "Finish the open destination picker first" }
        val extension = name.substringAfterLast('.', "").lowercase(java.util.Locale.ROOT)
        val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension) ?: "application/octet-stream"
        val intent = if (batch) {
            Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).putExtra(Intent.EXTRA_LOCAL_ONLY, true)
        } else {
            Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                .setType(mime).putExtra(Intent.EXTRA_TITLE, name)
        }
        destinationCode = code
        try {
            startActivityForResult(intent, if (batch) 4 else 2)
        } catch (error: Exception) {
            destinationCode = null
            event("dest", JSONArray(listOf(code, "")).toString())
            throw error
        }
    }

    @Deprecated("NativeActivity uses the platform activity result API")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        super.onActivityResult(request, result, data)
        when (request) {
            1 -> if (result == RESULT_OK && data != null) stage(selectionUris(data))
            2, 4 -> {
                val code = destinationCode ?: return
                destinationCode = null
                val uri = data?.data
                val path = if (result == RESULT_OK && uri != null) runCatching {
                    if (request == 4) checkBatchFolder(uri.toString())
                    val flags = data.flags and (Intent.FLAG_GRANT_WRITE_URI_PERMISSION or Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    contentResolver.takePersistableUriPermission(uri, flags)
                    uri.toString()
                }.getOrElse {
                    event("error", it.localizedMessage ?: "Could not open the chosen destination")
                    ""
                } else ""
                event("dest", JSONArray(listOf(code, path)).toString())
            }
            3 -> data?.getStringExtra("SCAN_RESULT")?.let { event("link", it) }
        }
    }

    private fun localTree(value: String): Uri {
        val tree = Uri.parse(value)
        require(tree.authority == "com.android.externalstorage.documents" && DocumentsContract.isTreeUri(tree)) {
            "Choose an on-device folder, such as a subfolder in Documents"
        }
        return tree
    }

    fun checkBatchFolder(value: String): String {
        val tree = localTree(value)
        val folder = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
        val flags = contentResolver.query(folder, arrayOf(DocumentsContract.Document.COLUMN_FLAGS), null, null, null)?.use {
            check(it.moveToFirst()) { "Folder is unavailable" }
            it.getInt(0)
        } ?: error("Could not inspect the folder")
        check(flags and DocumentsContract.Document.FLAG_DIR_SUPPORTS_CREATE != 0) { "Choose a writable folder" }
        return ""
    }

    private fun batchDocuments(tree: Uri): Map<String, Uri> {
        val children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
        return requireNotNull(contentResolver.query(children,
            arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME, DocumentsContract.Document.COLUMN_DOCUMENT_ID),
            null, null, null)).use { cursor ->
            buildMap {
                while (cursor.moveToNext()) {
                    put(cursor.getString(0), DocumentsContract.buildDocumentUriUsingTree(tree, cursor.getString(1)))
                }
            }
        }
    }

    fun batchNames(value: String) = JSONArray(batchDocuments(localTree(value)).keys.toList()).toString()

    private fun digest(input: InputStream): ByteArray {
        val hash = MessageDigest.getInstance("SHA-256")
        val buffer = ByteArray(64 * 1024)
        while (true) {
            val count = input.read(buffer)
            if (count < 0) break
            hash.update(buffer, 0, count)
        }
        return hash.digest()
    }

    private fun matchesSavedFile(file: File, document: Uri): Boolean {
        if (!file.isFile) return false
        val expected = file.inputStream().use(::digest)
        return requireNotNull(contentResolver.openInputStream(document)).use(::digest).contentEquals(expected)
    }

    fun reconcileBatchFile(value: String): String {
        val args = JSONArray(value)
        val documents = batchDocuments(localTree(args.getString(0)))
        val final = documents[args.getString(2)] ?: return ""
        check(documents[".aerofile-${args.getString(3)}.part"] == null &&
            matchesSavedFile(File(args.getString(1)), final)) {
            "The destination file is in use or its save could not be confirmed"
        }
        return final.toString()
    }

    fun publishBatchFile(value: String): String {
        val args = JSONArray(value)
        val tree = localTree(args.getString(0))
        val stage = File(args.getString(1))
        val name = args.getString(2)
        val temporaryName = ".aerofile-${args.getString(3)}.part"
        val folder = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
        val documents = batchDocuments(tree)
        check(name !in documents) { "The destination filename is now in use" }
        val temporary = documents[temporaryName] ?: requireNotNull(
            DocumentsContract.createDocument(contentResolver, folder, "application/octet-stream", temporaryName)
        ) { "Could not stage the document" }
        val descriptor = requireNotNull(contentResolver.openFileDescriptor(temporary, "rwt"))
        ParcelFileDescriptor.AutoCloseOutputStream(descriptor).use { output ->
            stage.inputStream().use { it.copyTo(output, 64 * 1024) }
            output.fd.sync()
        }
        check(matchesSavedFile(stage, temporary)) { "Could not verify the staged document" }
        check(name !in batchDocuments(tree)) { "The destination filename is now in use" }
        val final = requireNotNull(DocumentsContract.renameDocument(contentResolver, temporary, name)) {
            "This folder could not publish the staged document"
        }
        check(batchDocuments(tree)[name] == final) { "Check the destination folder to confirm the saved file" }
        return final.toString()
    }

    fun saveVerified(args: String): String {
        val paths = JSONArray(args)
        val source = File(paths.getString(0))
        val destination = Uri.parse(paths.getString(1))
        requireNotNull(contentResolver.openOutputStream(destination, "wt")).use { output ->
            source.inputStream().use { it.copyTo(output) }
        }
        return "saved"
    }
    fun openReceived(target: String) = ui {
        val uri = Uri.parse(target)
        startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri,contentResolver.getType(uri) ?: "*/*").addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
    }
    fun transferJob(action: String): String {
        val scheduler = getSystemService(JobScheduler::class.java)
        if (scheduler.getPendingJob(1) != null) return ""
        val network = NetworkRequest.Builder().addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_RESTRICTED).build()
        val job = JobInfo.Builder(1,ComponentName(this,TransferJob::class.java)).setRequiredNetwork(network).setUserInitiated(true).build()
        check(scheduler.schedule(job) == JobScheduler.RESULT_SUCCESS) { "Android could not schedule the transfer job" }
        return ""
    }
    fun browse(arg: String) = ui {
        ready = true
        consumeIntent()
        if (!watching) {
            net.registerDefaultNetworkCallback(network)
            watching = true
        }
        event("meter",net.isActiveNetworkMetered.toString())
        if (discovery == null) {
            val listener = object : NsdManager.DiscoveryListener {
                override fun onDiscoveryStarted(type: String) {}
                override fun onDiscoveryStopped(type: String) {}
                override fun onStartDiscoveryFailed(type: String, error: Int) { discovery=null;event("error","Nearby discovery failed ($error)") }
                override fun onStopDiscoveryFailed(type: String, error: Int) { event("error","Could not stop discovery ($error)") }
                override fun onServiceLost(service: NsdServiceInfo) { runOnUiThread {
                    resolved.remove(service.serviceName)?.let { nsd.unregisterServiceInfoCallback(it) }
                    event("lost",service.serviceName)
                } }
                override fun onServiceFound(service: NsdServiceInfo) { runOnUiThread {
                    if (resolved.containsKey(service.serviceName)) return@runOnUiThread
                    val callback = object : NsdManager.ServiceInfoCallback {
                        override fun onServiceUpdated(info: NsdServiceInfo) {
                            val id = info.attributes["id"]?.toString(Charsets.UTF_8) ?: return
                            val name = info.attributes["name"]?.toString(Charsets.UTF_8) ?: info.serviceName
                            val addresses = info.hostAddresses.mapNotNull { host ->
                                val address = host.hostAddress?.substringBefore('%') ?: return@mapNotNull null
                                if (host is java.net.Inet6Address) {
                                    val hostPart = if (host.scopeId != 0) "$address%${host.scopeId}" else address
                                    "[$hostPart]:${info.port}"
                                } else "$address:${info.port}"
                            }
                            if (addresses.isNotEmpty()) {
                                event("peer", JSONArray(listOf(info.serviceName, name, id, JSONArray(addresses))).toString())
                            }
                        }
                        override fun onServiceLost() { event("lost",service.serviceName) }
                        override fun onServiceInfoCallbackRegistrationFailed(error: Int) { resolved.remove(service.serviceName);event("error","Device resolution failed ($error)") }
                        override fun onServiceInfoCallbackUnregistered() {}
                    }
                    resolved[service.serviceName] = callback
                    nsd.registerServiceInfoCallback(service,mainExecutor,callback)
                } }
            }
            discovery=listener;nsd.discoverServices("_aerofile._udp",NsdManager.PROTOCOL_DNS_SD,listener)
        }
    }
    fun advertise(value: String) = ui {
        registration?.let { nsd.unregisterService(it) };registration=null
        if(value.isNotEmpty()){
            val (id,port)=value.split(" ")
            val info=NsdServiceInfo().apply {
                serviceName="AeroFile-${id.take(12)}";serviceType="_aerofile._udp";this.port=port.toInt()
                setAttribute("id",id);setAttribute("name",Build.MODEL)
            }
            val listener=object:NsdManager.RegistrationListener{
                override fun onServiceRegistered(info:NsdServiceInfo){event("ad","Discoverable nearby")}
                override fun onRegistrationFailed(info:NsdServiceInfo,error:Int){registration=null;event("ad","Advertisement failed ($error)")}
                override fun onServiceUnregistered(info:NsdServiceInfo){}
                override fun onUnregistrationFailed(info:NsdServiceInfo,error:Int){event("ad","Could not stop advertisement ($error)")}
            }
            registration=listener;nsd.registerService(info,NsdManager.PROTOCOL_DNS_SD,listener)
        }
    }
    override fun onDestroy(){
        contentResolver.unregisterContentObserver(motionPreference)
        discovery?.let { nsd.stopServiceDiscovery(it) }
        registration?.let { nsd.unregisterService(it) }
        resolved.values.toList().forEach { nsd.unregisterServiceInfoCallback(it) }
        if(watching) net.unregisterNetworkCallback(network)
        sources.shutdown()
        // Some changes, such as new wallpaper colors, recreate the Activity whatever the manifest
        // declares. winit allows one event loop per process and never ends it, so super.onDestroy()
        // would wait for it forever. End the process instead: stateNotNeeded in the manifest makes
        // Android reopen the screen in a new one rather than drop it.
        if (isChangingConfigurations) Process.killProcess(Process.myPid())
        super.onDestroy()
    }
}
