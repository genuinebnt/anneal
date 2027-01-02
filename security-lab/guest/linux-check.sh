#!/bin/bash
# Can this machine reach anything it should not? $1 is this PC's address list, separated by commas.
{
    for address in 1.1.1.1 8.8.8.8 ${1//,/ }; do
        for port in 53 80 443 445; do
            timeout 2 bash -c "exec 3<>/dev/tcp/$address/$port" 2>/dev/null && echo "reached $address:$port"
        done
        ping -c1 -W1 "$address" > /dev/null 2>&1 && echo "reached $address"
    done
    echo @@ports
    echo @@end
} > /tmp/lab/reach.txt
