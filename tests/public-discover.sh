# Exercise the graphical search field. A public ID is deterministic even when
# the whole-site keyword endpoint is unavailable or results have changed.
wait_match 'source=Website entries=[1-9].*episodes=0' 40
sleep 9
snap public-home
click 630 36
sleep 2
wtype -s 300 -d 65 '7481108346636864536' -s 500
sleep 2.5
snap public-typed
key Return
wait_match 'source=(Website|Catalogue) entries=1 .*episodes=[1-9]' 42
sleep 3
snap public-detail
test ! -s "$OUTCOME"
