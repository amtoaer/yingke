# Optional remote check, only after the public silent video tracks have been verified.
wait_match 'session=1 ep=1 .*size=352x272 path=Direct' 44
sleep 1
snap serial-first
# Jump to the end of the first episode. Record whether the server allows this seek.
click 922 736
for i in {1..35};do
    grep -q 'player open session=2 ep=2' "$log" && break
    sleep .5
done
if ! grep -q 'player open session=2 ep=2' "$log";then
    key n
fi
wait_match 'session=2 ep=2 .*size=480x360 path=Direct' 48
sleep .5
snap serial-next
if grep -q 'player eof session=1 ep=1' "$log";then
    echo 'PASS remote public serial, natural EOF after seek'
fi
echo 'PASS remote public serial, Direct episodes 1 and 2'
