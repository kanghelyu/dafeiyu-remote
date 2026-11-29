package remote.dafeiyu

import java.net.InetAddress
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class HostNetworkTest {
    @Test
    fun prefersGloballyRoutableIpv6OverPrivateIpv4() {
        val addresses = listOf(
            InetAddress.getByName("192.168.1.20"),
            InetAddress.getByName("2001:db8::20"),
        )
        assertEquals("2001:db8:0:0:0:0:0:20", HostNetwork.chooseReachable(addresses))
    }

    @Test
    fun fallsBackToPrivateIpv4WithoutGlobalIpv6() {
        val addresses = listOf(
            InetAddress.getByName("fe80::20"),
            InetAddress.getByName("10.20.31.40"),
        )
        assertEquals("10.20.31.40", HostNetwork.chooseReachable(addresses))
    }

    @Test
    fun ignoresLinkLocalOnlyNetworks() {
        assertNull(HostNetwork.chooseReachable(listOf(InetAddress.getByName("fe80::20"))))
    }
}
