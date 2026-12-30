# Live website, public full first episode. No individual address is persisted.
wait_match 'stream source=hongguo-public' 45
wait_match 'player tick session=1 ep=1 .*audio=[0-9].*path=Direct' 58
key space
wait_match 'pause=true .*path=Direct' 9
sleep .7
snap web-first
click 140 736 418 736
wait_match 'pos=(9[0-9]|10[0-9])\..*pause=true .*path=Direct' 28
snap web-seek
key space
sleep 2.5
key i
sleep 1.1
snap web-clock
key space
sleep .9
test ! -s "$OUTCOME"
grep -q 'session=1 ep=1 .*audio=[0-9].*path=Direct' "$log"
