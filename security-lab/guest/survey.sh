#!/bin/bash
# Lists what is on this Linux machine. Changes nothing.
export PATH="$PATH:/usr/local/bin:/opt/lab/venv/bin"
{
    echo @@version; . /etc/os-release; echo "$ID $VERSION_ID"
    echo @@bits; uname -m
    echo @@files; compgen -c | sort -u
    echo @@end
} > /tmp/lab/survey.txt
