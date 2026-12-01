package sh.aerofile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.job.JobParameters
import android.app.job.JobService
import android.os.Handler
import android.os.Looper

class TransferJob : JobService() {
    companion object {
        init { System.loadLibrary("aerofile") }
        @JvmStatic external fun active(): Boolean
        @JvmStatic external fun stopped(reason: Int)
    }
    private val handler=Handler(Looper.getMainLooper())
    override fun onStartJob(params: JobParameters): Boolean {
        val manager=getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(NotificationChannel("transfers","Transfers",NotificationManager.IMPORTANCE_LOW))
        val notice=Notification.Builder(this,"transfers").setSmallIcon(android.R.drawable.stat_sys_download).setContentTitle("AeroFile transfer").setOngoing(true).build()
        setNotification(params,1,notice,JOB_END_NOTIFICATION_POLICY_REMOVE)
        handler.post(object:Runnable {
            override fun run(){if(active()) handler.postDelayed(this,500) else jobFinished(params,false)}
        })
        return true
    }
    override fun onStopJob(params:JobParameters):Boolean{handler.removeCallbacksAndMessages(null);stopped(params.stopReason);return false}
}
