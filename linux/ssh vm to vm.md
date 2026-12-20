Install and enable the SSH server on BlackArch, then make the two VMs able to reach each other over the network.

**1. On BlackArch (VirtualBox)**

```
sudo pacman -S openssh
sudo systemctl enable --now sshd
systemctl status sshd
```

Find its IP:

```
ip -4 addr
```

**2. Networking (the part that usually breaks)**

VirtualBox and VMware are separate hypervisors, so their default NAT networks can't see each other. Pick one:

**Option A: Bridged on both (simplest)**

- VirtualBox: VM Settings → Network → Adapter 1 → *Attached to: Bridged Adapter*, and choose your real network card (Wi-Fi or Ethernet).
- VMware: VM Settings → Network Adapter → *Bridged*, and pick the same physical card.
- Reboot or reconnect both VMs. They'll get IPs from your router in the same range (e.g. `192.168.1.x`) and can reach each other directly.

Then, from Ubuntu:

```
ssh youruser@<blackarch-ip>
```

Bridged over Wi-Fi sometimes fails because some access points block bridged guests. If it does, use Option B.

**Option B: VirtualBox NAT with port forwarding**

- VirtualBox: Settings → Network → Adapter 1 (NAT) → Advanced → Port Forwarding → add a rule:
  - Protocol: TCP
  - Host IP: leave blank
  - Host Port: `2222`
  - Guest IP: leave blank (or the BlackArch IP)
  - Guest Port: `22`
- From Ubuntu (VMware), SSH to your **host machine's** IP, not the VM's:
  ```
  ssh -p 2222 youruser@<host-ip>
  ```
  If the VMware VM is NAT, the host's address as seen from the VM is usually the VMware NAT gateway side, like `192.168.x.1` on the VMnet8 adapter. Run `ip route` on Ubuntu to see it.

**3. Check connectivity first**

From Ubuntu:

```
ping <blackarch-ip>
nc -zv <blackarch-ip> 22
```

If ping works but port 22 doesn't, sshd isn't running or a firewall is blocking it. Check on BlackArch with `ss -tlnp | grep 22`.

**4. Hardening (recommended, especially on a pentest box)**

Use key-based login rather than passwords:

```
# On Ubuntu
ssh-keygen -t ed25519
ssh-copy-id youruser@<blackarch-ip>
```

Once key login works, disable passwords in `/etc/ssh/sshd_config` on BlackArch:

```
PasswordAuthentication no
PermitRootLogin no
```

Then `sudo systemctl restart sshd`.

If you hit an error such as "connection refused" or "timed out", paste the exact message and which option you used, and I'll narrow it down.