# Slow input and deliberate pauses on a catalogue that already contains matches.
# Only explicit submissions may change the result page or write history.
wait_match 'source=Catalogue entries=4 actors=0 more=true' 20
ctrl k
wtype -s 150 '暮色'
sleep .65
wtype -s 150 '列车'
sleep .8
snap search-draft
test "$(grep -c '^source=' "$log")" -eq 1
key Return
wait_match 'source=Catalogue entries=1 actors=0 more=false' 10
snap search-enter
click 904 35
sleep .4
wtype -s 150 '晚风'
sleep .65
wtype -s 150 '过站'
sleep .8
snap search-edit
test "$(grep -c '^source=' "$log")" -eq 2
click 948 35
sleep .7
snap search-click
test "$(grep -c '^source=Catalogue entries=1 actors=0 more=false' "$log")" -eq 2
click 904 35
sleep .5
snap search-recent
click 620 165
sleep .5
snap search-cached
ctrl k
ctrl a
wtype -s 150 '取消'
sleep .7
key Escape
sleep .5
snap search-escape
test "$(grep -c '^source=' "$log")" -eq 3
