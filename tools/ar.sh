#!/bin/sh
# SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
# SPDX-License-Identifier: MIT

# `ar` for Linux objects on macOS. Apple's own leaves out every object it does not know while it writes the
# table of contents, so ask for an archive without one. The linker does not need it.
case $1 in
s) exit 0 ;;
*) flags=$1; shift; exec ar "${flags}S" "$@" ;;
esac
