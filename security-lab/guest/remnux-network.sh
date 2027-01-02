#!/bin/bash
# REMnux becomes 10.77.0.1 on the sealed segment and answers every name and connection itself. Run as root.
mkdir -p /root/netplan-before-lab && mv /etc/netplan/*.yaml /root/netplan-before-lab/ 2>/dev/null
cat > /etc/netplan/99-lab.yaml <<'PLAN'
network:
  version: 2
  ethernets:
    lab:
      match: {name: "e*"}
      addresses: [10.77.0.1/24]
      dhcp4: false
      dhcp6: false
PLAN
chmod 600 /etc/netplan/99-lab.yaml
conf=/etc/inetsim/inetsim.conf
if [ -f $conf ]; then
    [ -f $conf.before-lab ] || cp $conf $conf.before-lab
    sed -i -E '/^#?\s*(service_bind_address|dns_default_ip)\s/d' $conf
    printf 'service_bind_address 10.77.0.1\ndns_default_ip 10.77.0.1\n' >> $conf
fi
cat > /usr/local/bin/lab-internet <<'PLAY'
#!/bin/bash
# Plays the internet for the malware machine: web, mail, DNS and more, and answers for every address. Ctrl+C stops it.
trap 'accept-all-ips stop' EXIT
accept-all-ips start
sudo inetsim
PLAY
chmod 755 /usr/local/bin/lab-internet
netplan generate
