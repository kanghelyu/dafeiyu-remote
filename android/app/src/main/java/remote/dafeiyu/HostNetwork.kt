package remote.dafeiyu

import android.content.Context
import android.net.ConnectivityManager
import java.net.Inet4Address
import java.net.Inet6Address
import java.net.InetAddress

internal object HostNetwork {
    fun reachableAddress(context: Context): String? {
        val manager = context.applicationContext.getSystemService(ConnectivityManager::class.java) ?: return null
        val network = manager.activeNetwork ?: return null
        val properties = manager.getLinkProperties(network) ?: return null
        return chooseReachable(properties.linkAddresses.map { it.address })
    }

    internal fun chooseReachable(addresses: List<InetAddress>): String? {
        val usable = addresses.filterNot { it.isLoopbackAddress || it.isMulticastAddress || it.isAnyLocalAddress }
        val globalIpv6 = usable.filterIsInstance<Inet6Address>().firstOrNull {
            !it.isLinkLocalAddress &&
                !it.isSiteLocalAddress &&
                '%' !in (it.hostAddress ?: "")
        }
        globalIpv6?.let { return it.hostAddress }
        val privateIpv4 = usable.filterIsInstance<Inet4Address>().firstOrNull { it.isSiteLocalAddress }
        privateIpv4?.let { return it.hostAddress }
        return usable.filterIsInstance<Inet4Address>().firstOrNull()?.hostAddress
            ?: usable.filterIsInstance<Inet6Address>()
                .firstOrNull { !it.isLinkLocalAddress && '%' !in (it.hostAddress ?: "") }
                ?.hostAddress
    }
}
