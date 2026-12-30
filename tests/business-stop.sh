wait_match 'session=1 ep=1 .*path=Direct' 49
click 1016 764
sleep .8
snap business-auto-off
key space
click 512 736 841 736
wait_match 'player eof session=1 ep=1 ' 36
sleep 2.4
if grep -q 'session=2' "$log";then exit 1;fi
snap business-eof
