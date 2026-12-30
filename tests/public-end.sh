# Verify real EOF and the boundary of the public catalogue.
wait_match 'player tick session=1 ep=1 .*audio=[0-9].*path=Direct' 65
click 160 736 882 736
wait_match 'ep=1 pos=20[0-9]\..*path=Direct' 32
wait_match 'player eof session=1 ep=1 ' 32
wait_match 'stream unavailable session=2 ep=2|player tick session=2 ep=2 .*audio=[0-9].*path=Direct' 48
test ! -s "$OUTCOME"
if grep -q 'stream unavailable session=2 ep=2' "$log"; then
    if grep -q 'player open session=2' "$log"; then exit 1; fi
    snap web-stopped
    echo 'PASS Hongguo EOF, episode 2 unavailable, no player opened for episode 2'
else
    snap web-next
    echo 'PASS Hongguo EOF, episode 2 playing with Direct import'
fi
