#!/bin/bash
# Runs a lab script as root. The password is deleted before anything else happens.
password=$(cat /tmp/lab/password 2>/dev/null); rm -f /tmp/lab/password
printf '%s\n' "$password" | sudo -S -p '' bash "$@" > /tmp/lab/run.log 2>&1
echo $? > /tmp/lab/run.done
