#!/bin/sh
# SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
# SPDX-License-Identifier: MIT

# Stands in for the system's `update` command. A test that sets AMR_UPDATE_RUN decides with files there what it says.
r=$AMR_UPDATE_RUN
[ -n "$r" ] && echo "$*" >> "$r/calls"
[ "$1" = start ] && exit 0
printf 'name SigerOS\nversion 0.2.0\nrunning 6.18.70-current-arm64\nfactory 6.18.70-current-arm64\nboot updated\n'
[ -n "$r" ] && [ -f "$r/busy" ] && echo "busy 1"
echo "back 1"
[ -n "$r" ] && [ -f "$r/guest" ] && echo "admin 0"
[ -n "$r" ] && [ -f "$r/job" ] && echo "job 2300000 3300000 system 0.2.1"
[ -n "$r" ] && [ -f "$r/pending" ] && echo "pending system 0.2.1"
[ "$1" = check ] && printf 'system 0.2.1 3300000 1 patch\nnote Fixes files that could not be opened from the desktop.\nnote The clock follows the chosen time zone.\nkernel 7.3.10-edge-arm64 90485560 1\nchecked 1798174800\n'
exit 0
