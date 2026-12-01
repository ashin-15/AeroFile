package sh.aerofile

import android.app.NativeActivity
import android.app.AlertDialog
import android.content.ClipData
import android.content.ClipboardManager
import android.widget.EditText
import android.webkit.MimeTypeMap
import android.app.job.JobInfo
import android.app.job.JobScheduler
import android.content.ComponentName
import android.content.Intent
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.Uri
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import com.journeyapps.barcodescanner.ScanOptions
import org.json.JSONArray
import java.io.File

class MainActivity : NativeActivity() {
    companion object {
        init { System.loadLibrary("aerofile") }
    }
    private external fun event(kind: String, value: String)
    private val nsd by lazy { getSystemService(NsdManager::class.java) }
    private val net by lazy { getSystemService(ConnectivityManager::class.java) }
    private var registration: NsdManager.RegistrationListener? = null
    private var discovery: NsdManager.DiscoveryListener? = null
    private val resolved = mutableMapOf<String, NsdManager.ServiceInfoCallback>()
    private var watching = false
    private var ready = false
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
    override fun onCreate(state: Bundle?) { super.onCreate(state); window.addFlags(android.view.WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS) }
    override fun onNewIntent(intent: Intent) { super.onNewIntent(intent); setIntent(intent); if (ready) consumeIntent() }
    private fun consumeIntent() {
        if (intent.action == Intent.ACTION_SEND) {
            intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)?.let(::stage)
                ?: intent.getStringExtra(Intent.EXTRA_TEXT)?.let { event("link", it) }
            intent.action = null
        }
    }
    private fun stage(uri: Uri) {
        Thread {
            runCatching {
                val name = contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
                    if (it.moveToFirst()) it.getString(0) else null
                }?.substringAfterLast('/')?.takeUnless { it.isBlank() || it == "." || it == ".." } ?: "shared-file"
                val dir = File(cacheDir, java.util.UUID.randomUUID().toString()).apply { mkdirs() }
                val file = File(dir, name)
                requireNotNull(contentResolver.openInputStream(uri)).use { input -> file.outputStream().use { input.copyTo(it) } }
                event("file", file.absolutePath)
            }.onFailure { event("error", "Could not read shared file: ${it.message}") }
        }.start()
    }
    fun copyInvitation(link: String) = ui {
        getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("AeroFile invitation", link))
    }
    fun editTarget(current: String) = ui {
        val input = EditText(this).apply {
            isSingleLine = true
            hint = "IP:port or invitation"
            setText(current)
            setSelectAllOnFocus(true)
        }
        AlertDialog.Builder(this).setTitle("Connect to a device").setView(input)
            .setPositiveButton("Use address") { _, _ -> event("link", input.text.toString()) }
            .setNegativeButton("Cancel", null).show()
    }
    fun pickFile(arg: String) = ui {
        startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), 1)
    }
    fun scanCode(arg: String) = ui {
        startActivityForResult(ScanOptions().setDesiredBarcodeFormats(ScanOptions.QR_CODE).setPrompt("Scan AeroFile pairing QR").createScanIntent(this), 3)
    }
    fun pickDestination(name: String) = ui {
        val extension = name.substringAfterLast('.', "").lowercase(java.util.Locale.ROOT)
        val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension) ?: "application/octet-stream"
        val intent = Intent(Intent.ACTION_CREATE_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType(mime)
            .putExtra(Intent.EXTRA_TITLE, name)
        startActivityForResult(intent, 2)
    }
    @Deprecated("NativeActivity uses the platform activity result API")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        super.onActivityResult(request, result, data)
        val uri = data?.data
        when (request) {
            1 -> if (result == RESULT_OK && uri != null) stage(uri)
            2 -> {
                if (result != RESULT_OK || uri == null) { event("dest", ""); return }
                contentResolver.takePersistableUriPermission(uri, data.flags and (Intent.FLAG_GRANT_WRITE_URI_PERMISSION or Intent.FLAG_GRANT_READ_URI_PERMISSION))
                event("dest", uri.toString())
            }
            3 -> data?.getStringExtra("SCAN_RESULT")?.let { event("link", it) }
        }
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
        discovery?.let { nsd.stopServiceDiscovery(it) }
        registration?.let { nsd.unregisterService(it) }
        resolved.values.toList().forEach { nsd.unregisterServiceInfoCallback(it) }
        if(watching) net.unregisterNetworkCallback(network)
        super.onDestroy()
    }
}
