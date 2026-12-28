# The scenarios of a folder from its start to its end: what OneDrive holds shown and read, what
# OneDrive changes arriving, a name longer than Linux takes, a directory that cannot be removed
# here, a name that cannot be used here, the emblems announced, and the folder forgotten.
# Sourced by guest.sh; each scenario has a folder of its own (scenario_folder.sh).

start_from_nothing_shows_onedrives_files_and_reads_them() {
    begin_folder
    seed_folder D R docs
    seed_folder E R empty
    seed_file A R a.txt 'at the top'
    seed_file B D b.txt 'inside docs'
    register_folder read-only
    check "the folder is a mount of the daemon's" "$(awk -v m="$F" '$2 == m { print $3 }' /proc/self/mounts)" fuse.k1drive
    check_holds "the folder is ready" "$(daemon status)" "state Ready"
    check "the folder shows what OneDrive holds" "$(listing)" "a.txt docs docs/b.txt empty"
    check "a file that was never read has its size and takes no space" "$(user "stat -c '%s %b' docs/b.txt")" "11 0"
    check "and is not downloaded" "$(state_of docs/b.txt)" online-only
    check "a folder says what is below it" "$(state_of docs) $(state_of empty)" "online-only online-only"
    check "nothing was downloaded to show the folder" "$(onedrive count GET dl/)" 0
    check_folder_holds docs/b.txt 'inside docs'
    check_folder_holds a.txt 'at the top'
    check_state docs/b.txt hydrated
    check_state docs hydrated
    check "a read-only folder takes no change" "$(errno_of "os.mkdir('made')")" EROFS
    check "nothing was changed in OneDrive" "$(onedrive changes)" 0
}

# Every directory lists itself and the one above it, an empty one too, which a file manager has
# nothing else to know by (Dolphin pasted nothing into it). A listing too long for one answer of
# the mount has each name once.
every_directory_lists_itself_and_the_one_above_it() {
    begin_folder
    seed_folder D R docs
    seed_folder E D empty
    register_folder
    check "the folder itself" "$(user "ls -aU | sort | tr '\n' ' '")" ". .. docs "
    check "an empty directory in it" "$(user "ls -aU docs/empty | tr '\n' ' '")" ". .. "
    check "the one above is the directory it is in" "$(user "stat -c %i docs/empty/.. docs | uniq | wc -l")" 1
    user "mkdir many && cd many && for n in \$(seq 1000 1599); do mkdir \$(printf '%0150d' \$n); done"
    check "600 long names, each once" "$(user "ls -aU many | sort | uniq -c | awk '{ n[\$1]++ } END { for (c in n) print c, n[c] }'")" "1 602"
    check "and again with their attributes" "$(user "ls -laU many | tail -n +2 | awk '{ print \$NF }' | sort -u | wc -l")" 602
}

# Parts of a file that is not on disk are read from OneDrive as they are asked for; read from
# its start to its end, the file is downloaded, and its copy stays in the folder itself.
file_that_is_not_on_disk_is_read_in_ranges_and_then_downloaded_whole() {
    begin_folder
    seed_random X R big.bin 20971520
    register_folder read-only
    check "the start of the file is OneDrive's" "$(cmp <(user "head -c 32768 big.bin") <(head -c 32768 "$SRC/seed-X") && echo equal)" equal
    check "bytes of its middle are OneDrive's" "$(cmp <(user "dd if=big.bin bs=4096 skip=2000 count=4 2> /dev/null") <(dd if="$SRC/seed-X" bs=4096 skip=2000 count=4 2> /dev/null) && echo equal)" equal
    check "a look at parts of it does not download it" "$(state_of big.bin) $(user "stat -c %b big.bin")" "online-only 0"
    check "read whole, it is OneDrive's" "$(is_seed big.bin X && echo equal)" equal
    check_state big.bin hydrated
    check "the copy takes the file's space" "$([ "$(user "stat -c %b big.bin")" -ge 40960 ] && echo yes || user "stat -c %b big.bin")" yes
    check "no download is left unfinished" "$(daemon staged)" "[]"
    local asked
    asked=$(onedrive count GET dl/X)
    check "a second read asks OneDrive for nothing" "$(is_seed big.bin X && echo equal) $(onedrive count GET dl/X)" "equal $asked"
    check "the service stops by itself" "$(stop_service)" Finished
    check "the folder itself holds the copy, the daemon stopped" "$($U cmp -s "$F/big.bin" "$SRC/seed-X" && echo equal)" equal
}

# No read of an empty file asks the mount for a byte, so its open downloads it, asking OneDrive
# nothing: its 0 bytes are whole as they are. A file manager that watches the folder reads it as
# on this computer then (#358).
empty_file_that_is_not_on_disk_is_downloaded_by_its_open() {
    begin_folder
    seed_file A R empty.txt ''
    register_folder read-only
    check "an empty file that was never opened is not downloaded" "$(state_of empty.txt)" online-only
    $U "$bin/watch-client" "$F" 60 attributes > "$LOGS/watch.out" &
    local watch=$!
    check_within 5 "the folder is watched" grep -qx watching "$LOGS/watch.out"
    check "it is opened and read" "$(user "cat empty.txt" 2>&1)" ""
    check_state empty.txt hydrated
    # The watch is stopped once it read the end, or once the time the state was given is over.
    wait_for 10 grep -q ' empty\.txt state=hydrated ' "$LOGS/watch.out"
    kill $watch
    wait $watch 2> /dev/null
    check "a watch of the folder read it as on this computer at its last event" \
        "$(grep ' empty\.txt ' "$LOGS/watch.out" | tail -1 | sed 's/^inotify: [A-Z|]* empty\.txt //')" "state=hydrated sync=none pin=none"
    check "nothing of it was asked of OneDrive" "$(onedrive count GET dl/A)" 0
}

changes_made_in_onedrive_arrive_in_the_folder() {
    begin_folder
    seed_folder D R docs
    seed_file A R edited.txt 'the first version'
    seed_file B R renamed.txt 'renamed'
    seed_file C R removed.txt 'removed'
    seed_file E D moved.txt 'moved'
    seed_file G R untouched.txt 'untouched'
    register_folder read-only
    download edited.txt
    download removed.txt
    printf 'changed in OneDrive' > "$SRC/theirs"
    onedrive edit A "$SRC/theirs" > /dev/null
    onedrive rename B R renamed-there.txt > /dev/null
    onedrive trash C > /dev/null
    onedrive rename E R moved.txt > /dev/null
    seed_folder N R arrived
    seed_file H N new.txt 'arrived later'
    daemon refresh > /dev/null
    check_within 20 "the new directory and its file arrive" folder_has arrived/new.txt
    check_within 20 "the removed file goes" folder_lacks removed.txt
    wait_for 10 user "grep -q 'in OneDrive' edited.txt"
    check "the folder shows what OneDrive holds now" "$(listing)" "arrived arrived/new.txt docs edited.txt moved.txt renamed-there.txt untouched.txt"
    check_folder_holds edited.txt 'changed in OneDrive'
    check_folder_holds renamed-there.txt 'renamed'
    check_folder_holds moved.txt 'moved'
    check_folder_holds arrived/new.txt 'arrived later'
    check "a file nothing happened to is still not downloaded" "$(state_of untouched.txt)" online-only
    check "nothing was changed in OneDrive by it" "$(onedrive changes)" 0
    check "the service stops by itself" "$(stop_service)" Finished
    check "the mount is off the folder" "$(mounted "$F" && echo mounted || echo off)" off
    check "nothing of the removed file is left in the folder itself" "$($U ls -A "$F" | grep -c removed)" 0
}

# #434: a name longer than Linux takes is shown as its beginning, `…` and its end, in whole
# letters; the file is read, changed and moved as any, OneDrive keeps its whole name all along,
# and the directory it is in is removed with it. A new name longer than Linux takes is refused.
long_name_is_shown_shortened_and_onedrive_keeps_it() {
    begin_folder
    local long shown
    # 130 Cyrillic letters and more: 260 bytes and more. With no space: the fake OneDrive's
    # commands are words.
    long="$(printf 'Отчёт_%.0s' $(seq 22))за_прошлый_год,_часть_первая.txt"
    # The beginning in whole letters of 157 bytes, and the end in whole letters of 80.
    shown=$(python3 -c 'import sys; n = sys.argv[1].encode(); print(n[:157].decode(errors="ignore") + "…" + n[-80:].decode(errors="ignore"))' "$long")
    seed_folder D R docs
    seed_file L D "$long" 'the first version'
    register_folder
    check "the folder shows the file shortened" "$(listing)" "docs docs/$shown"
    check "its name is one Linux takes" "$([ "$(printf '%s' "$shown" | wc -c)" -le 240 ] && echo yes)" yes
    check_folder_holds "docs/$shown" 'the first version'
    check_state "docs/$shown" hydrated
    user "printf 'changed here' > 'docs/$shown'"
    check_sent
    check "OneDrive has the change under the whole name" "$(onedrive compare "docs/$long" "$(expected 'changed here')")" equal
    user "mkdir work && mv 'docs/$shown' 'work/$shown'"
    check_within 20 "OneDrive moves the file and keeps its whole name" onedrive_has "work/$long"
    check "it is the same item" "$(onedrive id "work/$long")" L
    check "the folder shows it where it was put" "$(listing)" "docs work work/$shown"
    check "a new name longer than Linux takes is refused" "$(errno_of "os.mkdir('$(printf 'x%.0s' $(seq 256))')")" ENAMETOOLONG
    check "an rm -r of the directory that holds it goes through" "$(user "rm -r work 2>&1 && echo removed")" removed
    check_within 20 "the directory leaves OneDrive" onedrive_lacks work
    check_sent
    check "the file is in OneDrive's recycle bin" "$(onedrive bin | tr ' ' '\n' | grep -x L)" L
    check "OneDrive holds the rest as it was" "$(onedrive paths)" "docs"
}

# The owner's decision of 2026-10-11: a directory that holds in OneDrive something the folder
# cannot show cannot be removed here; what it shows is removed as asked.
directory_holding_what_the_folder_cannot_show_is_not_removed() {
    begin_folder
    local reserved=.k1drive-held.txt
    seed_folder D R docs
    seed_file A D a.txt 'shown'
    seed_file L D "$reserved" 'its name is one the daemon keeps for itself'
    register_folder
    check "the folder shows what it can" "$(listing)" "docs docs/a.txt"
    user "rm docs/a.txt"
    check "the directory is not removed" "$(errno_of "os.rmdir('docs')")" ENOTEMPTY
    check_within 30 "the removal of the shown file is sent" onedrive_lacks docs/a.txt
    check_sent
    check "the folder still shows the directory" "$(listing)" "docs"
    check "OneDrive still holds the directory and what could not be shown" "$(onedrive id docs) $(onedrive id "docs/$reserved")" "D L"
    check "one removal was sent" "$(onedrive count DELETE items)" 1
}

# The owner's decision of 2026-10-25: a name OneDrive holds with an item the folder cannot show
# is refused here at once, by mkdir and by rename, as OneDrive compares names, and the user is
# told once; nothing is renamed after the fact.
name_held_by_what_the_folder_cannot_show_is_refused() {
    begin_folder
    seed_folder D R Documents
    seed_notebook N D IT
    register_folder
    check "the folder shows the directory and the notebook, a file" "$(listing)" "Documents Documents/IT.onenote.html"
    user "mkdir Documents/IT-soname-krasnov"
    check_within 30 "the directory made here is sent" onedrive_has Documents/IT-soname-krasnov
    check "no directory is made at the notebook's name" "$(errno_of "os.mkdir('Documents/IT')")" EEXIST
    check "nor at a name that differs by case" "$(errno_of "os.mkdir('Documents/it')")" EEXIST
    check "a rename to it is refused" "$(errno_of "os.rename('Documents/IT-soname-krasnov', 'Documents/IT')")" EEXIST
    user "printf 'mine' > notes.txt"
    # What mv says of the refusal is coreutils' own, and not the same each time: it finds nothing at
    # the name, is told it is taken, and then asks a stat it never made what is there.
    echo "    $(mv --version | head -n 1)"
    check "mv of a directory to it is refused" "$(user "mv Documents/IT-soname-krasnov Documents/IT 2> /dev/null; echo \$?")" 1
    check "mv of a file to it is refused" "$(user "mv notes.txt Documents/IT 2> /dev/null; echo \$?")" 1
    check "each stays where it was" "$(user "test -d Documents/IT-soname-krasnov && test -f notes.txt && test -f Documents/IT.onenote.html && find . -mindepth 1 | wc -l")" 4
    check "the user is told once" "$(daemon activity | grep -o NameTakenInCloud | wc -l)" 1
    check_sent
    check "OneDrive holds the notebook and the rest as they were" "$(onedrive paths)" \
        "Documents Documents/IT Documents/IT-soname-krasnov Documents/IT/Group Documents/IT/Group/Inside.one Documents/IT/OneNote_RecycleBin Documents/IT/OneNote_RecycleBin/Deleted.one Documents/IT/Untitled Section.one notes.txt"
}

# The owner's decision of 2026-12-18 (#420): a OneNote notebook is a read-only HTML file that
# opens it in OneNote for the web, and nothing of what is in it is shown; a rename, a move and
# a removal of the file are done to the notebook in OneDrive, and an rm -r of a directory that
# holds it removes the directory with the notebook.
onenote_notebook_is_a_read_only_file_that_opens_it() {
    begin_folder
    seed_folder D R docs
    seed_notebook N D IT
    seed_file A R a.txt 'a file'
    seed_folder M R more
    seed_notebook Q M Diary
    register_folder
    check "the folder shows the notebook as a file, and nothing in it" "$(listing)" "a.txt docs docs/IT.onenote.html more more/Diary.onenote.html"
    check "the file is read-only" "$($U stat -c %a "$F/docs/IT.onenote.html")" 444
    check_holds "it opens the notebook's page" "$(user "cat docs/IT.onenote.html")" "/onenote/N\">"
    check "a write to it is refused" "$(errno_of "open('docs/IT.onenote.html', 'w')")" EACCES
    check "a rename onto it is refused" "$(errno_of "os.rename('a.txt', 'docs/IT.onenote.html')")" EPERM
    check "the notebook's own name is held" "$(errno_of "os.mkdir('docs/IT')")" EEXIST
    check_folder_holds a.txt 'a file'
    user "mkdir work && mv docs/IT.onenote.html work/Plans.onenote.html"
    check_within 20 "OneDrive renames and moves the notebook, its name without the extension" onedrive_has work/Plans
    check "the notebook is the same item" "$(onedrive id work/Plans)" N
    check "what is in it went with it" "$(onedrive id work/Plans/Group/Inside.one)" NGS
    check "the file is where it was put" "$(listing)" "a.txt docs more more/Diary.onenote.html work work/Plans.onenote.html"
    user "rm work/Plans.onenote.html"
    check_within 20 "the notebook goes to OneDrive's recycle bin" onedrive_lacks work/Plans
    check "with what is in it" "$(onedrive id work/Plans/Group)" absent
    check_sent
    check "one removal was sent, of the notebook" "$(onedrive count DELETE items/N)" 1
    # Whether the notebook's own removal is sent before the directory's is the plan's timing: not checked.
    check "an rm -r of a directory that holds a notebook goes through" "$(user "rm -r more 2>&1 && echo removed")" removed
    check_within 20 "the directory leaves OneDrive" onedrive_lacks more
    check_sent
    check "the directory and the notebook are in OneDrive's recycle bin" "$(onedrive bin | tr ' ' '\n' | grep -x -e M -e Q | tr '\n' ' ')" "M Q "
    check "the folder" "$(listing)" "a.txt docs work"
}

# #447: whoever watches the folder alone, as Dolphin's plugin always does, is told of every
# emblem that changed, and what it reads then is what holds: a file saved while the sync is
# paused, a waiting file at the top left out by the ignore list, and all pins taken off. A change
# of the pins is one touch of the folder itself, for all of them.
every_emblem_that_changes_is_announced() {
    begin_folder
    seed_folder D R docs
    seed_folder E D inner
    seed_file A E deep.txt 'deep in the folder'
    seed_file B R top.txt 'at the top'
    register_folder
    download docs/inner/deep.txt
    download top.txt
    daemon pause > /dev/null
    $U "$bin/watch-client" "$F" 600 attributes > "$LOGS/watch.out" &
    local watch=$! before
    check_within 5 "the folder is watched" grep -qx watching "$LOGS/watch.out"

    user "printf 'saved while paused' > top.txt"
    check_within 10 "a file saved while paused is told as waiting" last_read_of top.txt "state=hydrated sync=pending pin=none"
    user "printf 'saved while paused' > docs/inner/deep.txt"
    check_within 10 "and the directory above one, at the top" last_read_of docs "state=hydrated sync=pending pin=none"

    user "printf 'an image' > disk.iso"
    check_within 10 "a new file waits" last_read_of disk.iso "state=none sync=pending pin=none"
    check "the ignore list is changed" "$(daemon ignore '*.iso')" "the list is changed"
    check_within 10 "the waiting file it leaves out is told as such" last_read_of disk.iso "state=none sync=none pin=none"

    before=$(root_touches)
    check "a directory is pinned" "$(daemon pin "$F/docs")" "1 pinned"
    check_within 10 "the folder itself is touched for it" is_root_touched_after "$before"
    before=$(root_touches)
    check "a file is pinned" "$(daemon pin "$F/top.txt")" "1 pinned"
    check_within 10 "the folder itself is touched for that too" is_root_touched_after "$before"
    check "and the pins hold at any depth" "$(pin_of docs/inner/deep.txt) $(pin_of top.txt)" "1 1"
    before=$(root_touches)
    check "all pins are taken off" "$(daemon unpin "$F")" "1 unpinned"
    check_within 10 "the folder itself is touched for them" is_root_touched_after "$before"
    check "and no pin holds" "$(pin_of docs) $(pin_of docs/inner/deep.txt) $(pin_of top.txt)" "none none none"
    check "by one touch" "$(($(root_touches) - before))" 1
    kill $watch
    wait $watch 2> /dev/null
}
# last_read_of <name at the top> <attributes>: what the watch read of the name at its last event.
last_read_of() { [ "$(grep "^inotify: [A-Z|]* $1 " "$LOGS/watch.out" | tail -1 | sed 's/^inotify: [A-Z|]* [^ ]* //')" = "$2" ]; }
# The touches of the folder itself that the watch saw, and whether there are more than <count>.
root_touches() { grep -c '^inotify: ATTRIB $' "$LOGS/watch.out"; }
is_root_touched_after() { [ "$(root_touches)" -gt "$1" ]; }

# The owner's decision of 2026-10-11: Forget is never refused for what is unsent; the unsent
# files stay only here, as plain files of the user's.
forgotten_folder_with_unsent_changes_keeps_them_as_plain_files() {
    begin_folder
    seed_file A R a.txt 'the first version'
    seed_file B R online.txt 'never read'
    register_folder
    download a.txt
    onedrive outage on > /dev/null
    user "printf 'changed here' > a.txt && printf 'made here' > new.txt"
    wait_for 10 upload_queue_has_rows
    check "forgotten, though changes are unsent" "$(daemon forget)" forgotten
    check "the mount is off the folder" "$(mounted "$F" && echo mounted || echo off)" off
    check "the folder itself holds the files that were on disk" "$($U ls -A "$F" | tr '\n' ' ')" "a.txt new.txt "
    check "with the content changed here" "$($U cat "$F/a.txt" "$F/new.txt")" 'changed heremade here'
    check "and is the user's again" "$($U stat -c %a "$F" "$F/a.txt" "$F/new.txt" | tr '\n' ' ')" "755 644 644 "
    onedrive outage off > /dev/null
    sleep 2
    check "nothing was sent" "$(onedrive changes)" 0
    check "OneDrive still holds its version" "$(onedrive compare a.txt "$SRC/seed-A")" equal
}

# The group: every scenario of a folder from its start to its end.
mounted_folder() {
    echo "==== a folder from its start to its end ===="
    ip link set lo up
    for name in \
        start_from_nothing_shows_onedrives_files_and_reads_them \
        every_directory_lists_itself_and_the_one_above_it \
        file_that_is_not_on_disk_is_read_in_ranges_and_then_downloaded_whole \
        empty_file_that_is_not_on_disk_is_downloaded_by_its_open \
        changes_made_in_onedrive_arrive_in_the_folder \
        long_name_is_shown_shortened_and_onedrive_keeps_it \
        directory_holding_what_the_folder_cannot_show_is_not_removed \
        name_held_by_what_the_folder_cannot_show_is_refused \
        onenote_notebook_is_a_read_only_file_that_opens_it \
        every_emblem_that_changes_is_announced \
        forgotten_folder_with_unsent_changes_keeps_them_as_plain_files; do
        folder_scenario $name
    done
}
