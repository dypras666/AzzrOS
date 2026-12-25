#!/bin/sh
# SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
# SPDX-License-Identifier: MIT

# Stands in for `smb`: a computer called "pc" with one user, whose password is "rahasia".
read -r password
host=${2#//}
[ "$1" = umount ] && { : > "$SIGEROS_TEST/mounts"; exit 0; }
case $host in pc|pc/*) ;; *) exit 11 ;; esac
[ "$4/$password" = budi/rahasia ] || exit 10
case $1 in
list) printf 'Foto Lama\tDari tahun 2010\nC$\tDefault share\nProyek\t\n' ;;
mount)
    [ -d "$SIGEROS_TEST/net/budi/$host" ] || exit 12
    echo "//$host $SIGEROS_TEST/net/budi/$host cifs rw 0 0" | sed 's/Foto Lama/Foto\\040Lama/g' > "$SIGEROS_TEST/mounts"
    echo "$SIGEROS_TEST/net/budi/$host" ;;
esac
