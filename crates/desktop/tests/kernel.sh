#!/bin/sh
# Stands in for the system's `kernel` command.
echo "running 6.18.70-current-arm64"
echo "factory 6.18.70-current-arm64"
[ "$1" = check ] && printf 'latest 7.3.10-edge-arm64\nsize 90485560\nnewer 1\n'
exit 0
