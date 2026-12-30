wait_match 'session=1 ep=1 .*path=Direct' 42
for i in {1..50}; do [[ -e $NEXT_REQUEST ]] && break; sleep .1; done
test -e "$NEXT_REQUEST"
if grep -q 'player eof' "$log"; then exit 1; fi
key Right
sleep .75
key Right
wait_match 'player eof session=1 ep=1 ' 38
wait_match 'session=2 ep=2 .*audio=[0-9].*path=Direct' 39
wait_match 'comments session=2 count=18' 10
key space
sleep 1
snap business-next
key space
click 512 736 841 736
wait_match 'player eof session=2 ep=2 ' 36
wait_match 'stream unavailable session=3 ep=3 .*许可' 10
if grep -q 'player open session=3' "$log"; then exit 1; fi
