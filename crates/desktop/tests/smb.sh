#!/bin/sh
# Stands in for `smb`: a computer called "pc" with one user, whose password is "rahasia".
read -r password
host=${2#//}
[ "$1" = umount ] && { : > "$AZZROS_TEST/mounts"; exit 0; }
case $host in pc|pc/*) ;; *) exit 11 ;; esac
[ "$4/$password" = budi/rahasia ] || exit 10
case $1 in
list) printf 'Foto Lama\tDari tahun 2010\nC$\tDefault share\nProyek\t\n' ;;
mount)
    [ -d "$AZZROS_TEST/net/budi/$host" ] || exit 12
    echo "//$host $AZZROS_TEST/net/budi/$host cifs rw 0 0" | sed 's/Foto Lama/Foto\\040Lama/g' > "$AZZROS_TEST/mounts"
    echo "$AZZROS_TEST/net/budi/$host" ;;
esac
