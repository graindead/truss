# Changelog

Each release's notes on GitHub are taken from its section here (see
`.github/workflows/release.yml`), so add a `## vX.Y.Z` section before tagging a release.

## v0.1.74

- **Settings:** the credits now name CHOpt's author as GMS.

## v0.1.73

- **Browse:** a new search starts at the top of the list, wherever the last one was scrolled to.

## v0.1.72

- **Settings: Full-speed scans for FST.** With FST v2.8.0 installed, its tab has a switch for reading more
  songs at a time. Off by default, since it may cause performance issues during scans.
- **Settings:** FST v2.8.0 applies its settings while Clone Hero runs, so Truss no longer says to
  restart the game for them.
- **Settings:** Transparency is out of beta.

## v0.1.71

- **Leaderboards:** a Refresh button on every one, in Browse, Library and Watched. The scores stay up
  while it checks, and if it can't it says why.
- **Stats: a new look.** The whole page is laid out like a score card, with your picture blurred behind
  it. Your Truss Rating is the big number, your full combos are a bar split by tier, and both hardest
  FCs show at once. What each part counts is shown when you point at its name.
- **Stats: comparing players.** The two face each other with the charts each is ahead on between them,
  and every number is a bar they share. "Furthest ahead" leaves out charts won by score alone.
- **Stats: pick a layout before saving a card.** Save as PNG opens a preview of it as Wide, Tall,
  Banner or Classic, to copy or save. Comparisons have the same four.

## v0.1.70

- **Settings: a tab for each section.** Folders, Clone Hero, Downloads, Chart sources, Chart preview,
  Appearance, Updates and Credits. Hover the ⓘ beside a setting for what it does.
- **Settings: FST's options.** With FST installed there's a tab for it: the highway layouts for 2, 3
  and 4 players, the mouse in the server browser, and rescanning from Truss. FST v2.7.0 adds
  switches for the play history, long paths, Escape to pause, the background frame cap (best left on)
  and the mouse in Clone Hero's menus (experimental, off by default).
- **FST:** Truss doesn't offer to replace an FST build that isn't one of its releases.
- **Search boxes:** the ones in Library, Packs, Watched and Pathing have an × to clear them, as
  Browse's does.

## v0.1.69

- **Pathing: your squeezes.** Your play on a path now marks the notes you squeezed and reverse
  squeezed (green) and the ones you failed to (orange), with what each cost. It also says when a
  phrase was saved for the next activation, or should have been. Needs the next FST version, and
  only songs played with it have them.
- **Pathing: Lowest for optimal.** Finds the best path with the least squeeze, then the least early
  whammy, that still score as much as 100% of both, and sets the sliders to them.
- **Library:** a chart's Path button opens it in Pathing and finds its path.
- **Packs: a new look.** Packs are cards with their banners, and the one you pick opens beside them:
  its downloads, every song in it (tier by tier, with a tick on the ones you have) and its
  description. Open folder opens an installed pack.
- **Packs:** a newly released pack shows as installed once you have it, as older ones do.

## v0.1.68

- **Whammy pauses (CHOpt-TR, off by default).** While two Star Power sustains are held, keeping the
  whammy still for a quarter of a second, letting go of one just before its end and then whammying
  again counts the rest of it twice. The path image marks when to stop, let go and start again, only
  where the path needs it.
- **CHOpt-TR** counts a very short sustain as soon as its note is hit early, as the game does. A few
  paths score a little more.

## v0.1.67

- **Pathing: CHOpt-TR.** Truss's own CHOpt version, with timing closer to Clone Hero v1.1's. Pick it
  in the version drop-down. 1.19 is still the usual one, and 1.19 and 1.13.2 still match CHOpt.
- **Easier paths and backups (CHOpt-TR).** The best path at 75, 50, 25 and 0% squeeze and what each
  costs, and where to activate after a missed phrase or activation.
- **Early releases (CHOpt-TR, off by default).** Where Star Power sustains overlap, letting go of the
  first just before its end and then hitting the next counts the overlap's whammy twice. Paths use
  it where it helps, and the path image marks which fret to let go of and how many ms late (+) or
  early (-) to hit the next note. The timing is tight.
- **Your play** is only drawn on the path once you pick one.

## v0.1.66

- **Pathing: your play next to the path.** Your latest play of the chart is drawn on its path as soon
  as you finish the song, with your activations, the notes you missed and how far you were from the
  path's score. Each activation says whether it was on path, late, ended early or not used, and
  about what that cost. Earlier plays can be picked too. Only with FST installed, for songs
  played alone. The activations need FST v2.5.0 or later.

## v0.1.65

- **FST:** the next FST version keeps its files in a folder of its own, `FST`, in Clone Hero's folder.
  Truss reads the play history and rescan answers from there, and from the old place for FST v2.3.0
  and older.
- Removing FST also clears its files out of that folder. The play history stays.

## v0.1.64

- **Leaderboards** have a box to hide sped up runs, in Browse, Library and Watched.
- **Patterns:** click one of a chart's patterns to loop the place that has the most of it in the
  preview, then step through everywhere else it is.
- Charts are tagged with every pattern in them, without percentages. The pattern filters find any
  chart with the pattern, or only those with at least a certain amount of it.
- **Weak spots:** a chart opens at its Patterns tab, looping the pattern you picked, and patterns
  are always those at normal speed.
- **Weak spots:** charts to practice on show right away, from the last time your library was rated.
- **New patterns:** zigs are now triple, quad or quint zigs. Modified zigs go up through some frets
  and back down through others (R-B-O-B-Y), or have a wiggle at one end (G-R-Y-R-Y-R). Modified
  sweeps have it halfway (G-R-Y-B-Y-R-Y-R), and modified chimneys are chimneys without the way back
  down (G-B-R-Y). Triplets, quads and zigs also count when their top note changes.
- Fewer wrong patterns: a trill is at least 5 notes, a trill with one more note isn't a wall or a
  castle, and walls and castles aren't also chimneys. Ladders may skip a rung (R-G B-Y O-B). More
  sweeps are found: with one more step back (R-Y-B Y-B Y-B-O), triplets that jump on the way
  (O-Y-R Y-R-G), or two-note steps that jump about (R-G O-B Y-R B-Y).

## v0.1.63

- Fixed: Weak spots could stay on "Reading your plays…" for minutes in a big library, and started
  over with every play. A progress bar now shows how far the reading is.

## v0.1.62

- **Weak spots:** a new tab on Stats with the note patterns you miss most, next to your other notes
  at the same speed. Pick a pattern for the songs you missed it in and charts in your library to
  practice it on. It shows if you have Faster Scanning Thing, which records the notes you miss in
  new plays, and also uses the replays older versions of Clone Hero saved.
- **FST updates:** if you have Faster Scanning Thing, a button at the top now updates it when there's
  a newer version for your Clone Hero, like Truss's own.
- **Watched:** the highlight on the selected score fits its row.

## v0.1.61

- **New score cards:** click a score on a leaderboard for its card, now built around the song's
  album art, with Clone Hero's own crown for full combos and how much each part added to the score.
- **Optimal scores:** cards show how close a run came to the most points the chart can give (5-fret
  parts). A full combo that reaches it gets a purple crown.
- **Missed notes:** a chart's details in Library show which sections you missed notes in, for one
  play or on average. It covers plays made while Truss is open, the last song you played before
  opening it, and any replays Clone Hero has saved.
- **Local scores:** another new tab there, listing every run of yours that Truss can find on the
  chart, not just your best. Click one for its card.
- **Library** has a new layout: filters in the toolbar and a chart's details beside the list. You
  can also sort by Recently played.
- **Leaderboards** now include runs at every speed, with a tag on those not at 100%. The place on a
  score card is among runs with the same speed and modifiers.
- **Stats:** click a run under Top runs for its score card.

## v0.1.60

- **Fixed:** Previews of many songs skipped a hundredth of a second here and there, which could
  also put a song's separate audio tracks out of step.

## v0.1.59

- **Fixed:** Truss Rating left out v12's note adjustment for charts in your own library, so the
  same player could show a different TR on different computers. Numbers may change, for you and for
  anyone you look up.

## v0.1.58

- **Note patterns:** chart details in Library and Browse show tags for the patterns a chart is full
  of, or has a real section of: trills, triplets, quads, quints, ladders, zigs, quint zigs,
  chimneys, reverse chimneys, castles, walls, sweeps and stamina strumming. Hover a tag for an
  example.
- **Pattern filters:** Patterns pills in Advanced search (Fretwork) and in Library. Click a pill
  once for charts with the pattern, again for charts without it. Library reads your charts once in
  the background to find their patterns, with a progress bar while it does.
- **Truss Rating v12:** a chart's level now also depends on its notes (fast runs, HOPOs and taps,
  chord changes, reach, stamina), up to two levels either way, for guitar. Totals stay about the
  same on average.
- Charts read for their Fretwork tiers and patterns are remembered between sessions, so they aren't
  read again.
- **Fixed:** Advanced search said RhythmVerse charts weren't included even with RhythmVerse off.

## v0.1.57

- **Truss Rating:** skill points are now called Truss Rating (TR), with a new formula (v11). Misses
  cost more, long charts and full albums are worth more the longer they are, and easy full combos
  earn less. Everyone's numbers change.
- **Pathing:** the squeeze, early whammy and activation opacity gauges move in steps of 1. Click
  one and use the arrow keys, or type the value into its box.
- **Fixed:** Watched could show an old place on a chart after you'd beaten your score there.
- **Fixed:** song details on Watched lost their colors a moment after showing.

## v0.1.56

- **Play counts in Library:** a chart's details show how many times you've played it and about how
  long that comes to, and you can sort by either.
- **Most played:** a new list on Stats of the songs you've spent the most time on, from every run
  you've submitted.
- **Hours open:** click the hours played box on your own card to see how long Clone Hero has been
  open instead, menus and restarts included.
- **Saved player cards** show your hardest FC at 100% and your hardest sped-up one together, and
  your hours played and open on your own card. Long song titles shrink to fit.

## v0.1.55

- **Paths for Clone Hero v1.0 and 4080:** Pathing has a drop-down to choose between CHOpt 1.19, for
  Clone Hero v1.1, and CHOpt 1.13.2, for v1.0 and the 4080 tournament version.
- **Path image names:** any settings you've changed are now in the file name by default, like
  `Artist - Song path [50% squeeze]`. There's a button for the CHOpt version too.
- **Fixed:** finding a path could fill up your memory on charts that end on a giant sustain at
  999,999 BPM. Truss now stops and says so.

## v0.1.54

- **Fixed:** a chart preview kept playing for a while after closing Truss.
- **Fixed:** a preview playing in Library kept going when you jumped to Browse by searching or
  opening Advanced.

## v0.1.53

- **Score cards:** click any score on a leaderboard to see its card: what was played and how, the
  stats, and where the points came from. Right-click it (or press Copy) to copy it as a picture,
  or save it as a PNG.
- **No FC yet:** a new Advanced search filter in Browse for charts nobody has full-comboed on the
  leaderboards, or played at all, on the instrument and difficulty you've picked.
- **Local scores in the Library:** full combos and plays that Clone Hero keeps on your computer
  now count beside the ones from the leaderboards.
- **Pathing:** choose how solid activations are drawn, which folder path images go in, and how
  their files are named (with the song, the score and your path settings). The tab shows which
  CHOpt version it uses. Video calibration is gone.
- **First places:** one Update button that reads the newest scores first and also looks at second
  places again, in case the score above was removed. Stopping an update no longer makes later ones
  skip charts, and the list scrolls in a box of its own.
- **Stats:** longest FCs show how long they took, and comparing players links to both of their
  leaderboard pages.
- **Searching for symbols** works: ✞ finds Justice's † album instead of every chart.
- **Password-protected downloads** say so, instead of being reported as broken.
- A leaderboard's website link is above its scores instead of below them.

## v0.1.52

- **Watched tab:** keep an eye on your place on the leaderboards you pick. Watched scores are
  checked in the background when Truss opens (or on Refresh) and grouped into holding #1, in the
  top 9 (all the game's leaderboard shows) and below it. Losing #1, leaving the top 9, getting
  back and smaller moves are marked until you've seen them.
- **Add scores:** your last 25 runs (or search all of them) with your place where it's known.
  **Find missing places** looks up the ones on screen, and **Find #1s** watches every chart
  you're #1 on, looking up the rest if you like (it takes a while, so it warns first; what's
  found is saved as it goes and shared with Stats' First places).
- **Score details:** click any score for its album art, details and leaderboard beside the list,
  with your row highlighted. The art comes from your own copy of the chart when its notes match
  the leaderboard, otherwise from Encore.
- **Sped-up runs** are looked up on their own speed's leaderboard, in First places too, so a #1
  at 150% counts.

## v0.1.51

- **Tidier chart details:** the details beside a search result and under an open Library chart
  now look the same: album, genre, charter and year with length in one grid, issues as a tag
  beside Solos and Lyrics, and More like this, Drive and Copy link as one row of text links.
- **Charter or Fretwork tiers:** a switch above the difficulties shows either the charter's tiers
  or Fretwork's. Where one has no tier for an instrument, the other stands in (drawn fainter).
  Charts with up to three instruments show one per line, with the bars filling the pane.
- **Only charted instruments** are listed: a tier in song.ini for a part with no notes (such as
  Rhythm on a chart without one) no longer shows.
- **Find a chart by its link:** paste an Encore chart link (or its hash) into the search box to
  find that exact chart. This replaces Advanced search's Hash field and the Copy hash link.
- **Search box:** an × on the right clears the search.
- **Under the hood:** dependencies are checked for known vulnerabilities and licences on every
  push, a few flagged ones were updated, and Windows taskbar setup no longer undoes COM set up
  by someone else.

## v0.1.50

- **First places:** a player's Top runs has a First places tab that finds every chart where they
  hold #1 (on a button; a full check takes a while, as the leaderboard allows about 50 look-ups
  a minute). The list is kept, and **Update** only checks new charts, charts played since, and
  current #1s.
- **Unrated charts:** charts the bundled ratings don't cover are rated from your own copies, so
  more of a player's runs count toward their stats and skill points.
- **Tidier Stats page:** strong suits and weak spots are gone, the top-run lists sit in tabs,
  skill points by instrument only show for players with more than one, and the hardest FC shows
  the 100% speed one by default.
- **Title-bar tabs** look like the page tabs: an accent underline under the current one.
- **Preview:** an open note's (or kick's) hit flame lights each striker, as in the game, instead
  of one long flame across the strike line. The section list opens as a drop-down below its
  button again.
- **RhythmVerse** is off by default as a search source for new settings.

## v0.1.49

- **Stats tab:** player stats have a tab of their own, between Tools and Settings, instead of
  being inside Tools.
- **Skill points:** very short charts and extreme speeds no longer earn huge points (a 4-note
  chart at 5000% speed was worth over 1,000). Runs faster than 300% count as 300%, charts under
  200 notes earn a share of their points, and sped-up tiers are estimated better for short
  charts. Most players' totals don't change.

## v0.1.48

- **FST versions:** Settings now lists every FST release, each with the Clone Hero build it works
  with, and shows which build your game is. Install or switch to any version, older ones too, so
  you don't have to update Clone Hero to keep using FST. If the installed FST is for a different
  build, Settings says so and names the one to pick.
- **Color profile editor:** sustains are drawn with Clone Hero's own sustain art, and drum toms
  no longer show a stray streak (toms and cymbals had each other's shine).

## v0.1.47

- **Tabs in the title bar:** Browse, Packs, Library, Tools and Settings now sit in the title bar,
  like Bridge, so the search box gets the whole row below them.
- **Overstrums:** a player's Near-FCs say overstrums for guitar and the like, and overhits for
  drums (they said overhits for everything).

## v0.1.46

- **Skill points (pp):** player pages now show a skill number in the style of osu!'s pp, next to
  the score rank. Each rated Expert run earns points for how hard the chart is (Fretwork's tier)
  and how well it was played: misses cost points (less on long charts), long medleys and full
  albums earn more, and Precision Mode counts as a stricter hit window. A player's total adds
  their best runs, each worth 95% of the one before, so a few great runs beat many easy ones.
  Each instrument has its own total; the new Skill points section lists them with each one's top
  runs, and comparing two players shows both side by side. Unrated charts earn nothing yet.

## v0.1.45

- **Drop to install:** drag a chart onto the Truss window to install it, for charts shared
  privately. A .zip, .7z or .rar with one chart goes into your Songs folder; one with several is
  a pack and goes into your pack folder, laid out exactly as its author made it (tier folders
  and all). .sng files and chart folders work too. Nothing is overwritten (a "(2)" is added to a
  name that's taken), and the file you dropped is left as it was.

## v0.1.44

- **Safer deleting in Library:** after "Select all shown", the button under your mouse is now
  Clear, not Delete. Deleting the selected charts opens a warning with its own Delete button,
  which only works after a couple of seconds (Cancel, any other click, or 10 seconds dismiss it),
  so quick clicks can't delete your songs. Every other Delete button ignores a second click
  that comes too fast to be on purpose.
- **Library sorting:** hardest or easiest first, by Fretwork's tier or by the difficulty the
  charter gave (song.ini). The first library scan after updating reads every chart once.

## v0.1.43

- **FST in Settings:** installing or updating FST works again with its newest releases. Truss now
  checks the download against GitHub's own checksum for the file. FST can also be **removed**
  there (its files go to the Recycle Bin; click twice to confirm, with Clone Hero closed).

## v0.1.42

- **Browse:** "My level" is gone. While Clone Hero runs with FST, a **Rescan** button takes its
  place (it says "Rescanned ✓" for a moment after). The buttons along the top sit closer together.
- **Advanced search:** a "my level" pill beside the Fretwork difficulty tier fills in your level.
- **Settings > Directories:** install or update FST from its GitHub releases. The download is
  checked against the release's checksum, Truss never replaces another mod's `winhttp.dll`, and
  Clone Hero needs to be closed while it's installed.
- **Library:** the open chart has its own Delete (to the Recycle Bin, after a second click).
  "Rescan" is now "Refresh", and "Your play" is now "Your scores".
- **Delete buttons** on Browse and Library go back from "Confirm" after 5 seconds.

## v0.1.41

- **Rescan in Clone Hero:** with Clone Hero running with the [FST mod](https://github.com/graindead/faster-scanning-thing) (v1.6.0 or later), the
  Library page has a "Rescan in Clone Hero" button. Clone Hero rescans as if you'd pressed F9,
  and Truss shows "Clone Hero is scanning…", how long it took, or why it didn't (for example
  "Go to the main menu or song select"). Clone Hero doesn't need to be in front. Works in an
  online lobby too, where FST also sends your updated song list to the server.
- **Settings > Downloads:** "Connect to Clone Hero through the FST mod" (on by default) turns all
  of this off when you'd rather Truss didn't look for it.
- **Settings > Downloads:** "Rescan Clone Hero after downloads" (off by default) asks for that
  rescan when a batch of downloads finishes.

## v0.1.40

- **Player Stats:** refreshing a player you've looked up before is much faster: only their newest
  scores are fetched, and the rest come from what Truss already has. A player's first look-up
  is quicker too (shorter pauses between pages, still within the server's limits).
- **Saved cards:** player and comparison cards are drawn in your theme's colours. On the
  comparison card, "tied" only shows when there are ties, and each player's biggest lead gets
  its own line so long song names fit.

## v0.1.39

- **Preview:** section names show in their Clone Hero colours in the section list, instead of
  as raw `<color>` tags. Pick a section from the list that opens over the highway.

## v0.1.38

- **Theme editor:** a new Details section lets a custom theme recolour the ✓ on charts you have,
  the ✓ for another version, the RhythmVerse badge, selected rows, panels and secondary text on
  their own. Each stays on Auto (following the main colours) until you pick one, and the preview
  shows them all. Older theme files still import.
- **Advanced search:** more compact. Features and Reset / Close / Search share one line, Exact and
  Exclude are small "exact" / "not" pills, and features use the same pills as the rest of Truss.
- **Scrolling:** starting a download no longer jumps the Packs or Browse list back to the top, and
  nor does opening Advanced search or maximizing the window.
- **Download N charts:** its text is now readable on every theme, including pale accents like
  Scallop's.

## v0.1.37

- **Chart details:** long song titles wrap onto more lines instead of being cut off at the edge
  of the panel, and so do colour-tagged artist and charter names.

## v0.1.36

- **New title bar:** Truss draws its own, in your theme's colours, so frosted glass now reaches
  the top of the window. Drag it to move, double-click to maximize; resize from any edge. Rounded
  corners on Windows 11, and no harsh border line.
- **Smaller windows:** Truss can now be made as small as 860×600. The Library toolbar wraps onto
  a second line instead of running off the edge.
- **Chart details:** in a short window the album art sits small beside the title, and Download
  and Preview come right under the song info, so they're in view without scrolling. Feature tags
  wrap instead of splitting.
- **Library and Packs:** the count boxes and pack filters are now matching one-line pills (count,
  then label), grouped on the Library page into Library, Clean-up and Your play.

## v0.1.35

- **New theme: Scallop.** A black and white tuxedo look with a silver accent, named after
  Scallop, a black and white cat who means business. Pick it in Settings → Theme; the taskbar
  icon turns black and silver to match.

## v0.1.34

- **Player Stats:** when comparing two players, "Save comparison as PNG" saves a side-by-side
  card: each player's rank, accuracy, full combos, FC rate and hours (the better number
  highlighted), their hardest FC with their next three hardest under it, and the head-to-head
  score on the charts you share, with the biggest lead. Tiers on both cards come from Fretwork.
- Each player's hardest FC box now switches between sped-up and 100% on its own when comparing.

## v0.1.33

- **My level:** no longer needs five full combos. Every Expert guitar run on a rated chart in
  your library counts (an FC or 95%+ as the chart's tier, 85–95% one tier lower, below that two
  lower), so one run is enough to get suggestions.
- **Profile Editor:** colour each letter of your name on its own ("Per letter"), and give
  gradients up to 8 colours with the + and − buttons. The name preview is now drawn in Clone
  Hero's own font (read from your Clone Hero install), and ticking Bold shows in it.
- **Player Stats:** sped-up FCs now count as harder. Their difficulty is estimated at the speed
  played, so a 125% FC can be your hardest; its tier shows at that speed, with the chart's
  normal tier beside it. Click the hardest FC box to switch between your hardest sped-up FC and
  your hardest at 100%; a saved card shows whichever is chosen.

## v0.1.32

- **Under the hood:** a large tidy-up that shares code which had been copied between parts of
  Truss (downloads, caching, chart reading, the colour pickers and more). Track hashes, Fretwork
  ratings and difficulty graphs are unchanged, checked against hundreds of real charts.
- **Pathing:** song files saved as UTF-16 big-endian text are now read correctly.
- **RhythmVerse downloads:** a file name with an unusual `%` sequence can no longer crash the
  download.
- **Google Drive folders:** empty subfolders in a Drive download are no longer created.

## v0.1.31

- **Player Stats (Tools):** your Clone Hero player card and stats, shown as soon as you open
  Tools: averages, hardest FCs, near-FCs, accuracy by Fretwork tier, strong suits and weak
  spots, and how your form has changed. Look up any player by name, or compare two side by
  side, including who's ahead on the charts you've both played. Save a card as a PNG to share.
- **Profile Editor (Tools):** edit your Clone Hero profile. Colour your name (one colour or a
  gradient, bold or italic), and change its colour profile, highway, note speed and other
  settings. Close Clone Hero first; a backup of the old file is kept.
- **Tools tabs:** renamed and reordered: Player Stats, Pathing, Profile Editor, Color
  Profiles (was Note colors), Scene Switcher, Themes, Repair bad songs.
- **Window size:** the window can't be made smaller than its normal size any more, where the
  layout used to break (smaller screens still get a window that fits).

## v0.1.30

- **Preview volume:** every preview now starts at 5% volume instead of the last volume used, so a
  loud chart can't catch you out. Turn it up with the slider or the up and down keys (5% a press).
- **Loud charts:** preview audio that goes over full scale is limited, so it's never louder than
  the volume allows.

## v0.1.29

- **My level:** a button in Browse that shows Encore charts at your level (the Fretwork tier of
  most of your Expert guitar full combos) and one tier above. Press it again for every chart.
- **More like this:** on any chart's details, finds Encore charts that play like it (strums, taps,
  chords, speed and difficulty), most alike first.
- **Library:** Near FC now goes by missed notes (5 or fewer, or set your own limit), and Your level
  by Fretwork tiers instead of the difficulty charters gave.
- **Drums:** RhythmVerse charts are left out when Quality Reviewed or a drum type is picked, since
  they can't be filtered by either (they used to show unfiltered).
- **Top bar:** picking drums no longer moves every filter to a second row, and the spacing around
  the search box is even.

## v0.1.28

- **Refresh:** a Refresh button next to Advanced searches again, picking up charts uploaded while
  Truss is open (and asks RhythmVerse for new ones when it's on).
- **Deselect:** click the selected chart again to deselect it.
- **Security:** Windows calls for thread priority and saved sign-ins now go through well-used
  libraries instead of Truss's own unsafe code (saved Twitch and Ouvert sign-ins keep working).

## v0.1.27

- **Faster start:** charts show in Browse about a second after opening instead of four or five
  (RhythmVerse charts come from the local copy straight away, not its website).
- **Gentler on slow drives:** each start, only chart folders that are new or changed are looked
  at (here, about 2,000 folders instead of 33,000), quietly in the background. Rescan, and once a
  week on its own, still checks every one.
- **Less memory while previewing:** about a third less while a chart plays, and most of it is
  given back when the preview closes.
- **Library:** smaller and quicker library cache, and quicker refreshes when scores or lyrics
  update.
- **Leaderboards:** now read through open-chl-api, an unofficial client for Clone Hero's
  leaderboards (no change in what you see).

## v0.1.26

- **Chart preview:**
  - **Your highway:** uses the highway picked in your Clone Hero profile: one of the game's own,
    or an image from Custom\Highways.
  - **Lefty flip:** when it's on in your profile, the lanes run the other way, as in the game.
  - **Beat lines:** measure, beat and off-beat lines across the highway, placed and drawn as
    Clone Hero does.
  - **Practice:** jump to a section, loop it, and slow down to 50-100% without changing the pitch.
- **Library:**
  - **Your scores:** your best play on each chart from Clone Hero's leaderboards, in a new Score
    column, with Played and Full combo filters. Your account is found in the game's logs; if
    more than one plays on this computer, choose whose in Settings > Directories.
  - **Near FC:** charts you've hit 99% or more on without a full combo, closest first.
  - **Your level:** unplayed guitar charts rated at the level most of your full combos are at.
  - **Exact copies:** finds charts that are the same file more than once and can move the spare
    loose copies to the Recycle Bin (copies in packs are never touched).
- **Security:** temporary files stay in Truss's own folder, and the release build's tools are
  pinned to fixed versions.

## v0.1.25

- **Star Power paths:** Open image (or click the path) opens the full path image in your image
  viewer. It's saved in Pictures\Truss, and opening it again reuses the same file.

## v0.1.24

- **Settings > Directories** lists only the folders Truss uses: songs, pack downloads and
  Clone Hero (the hidden Issue scanner's folders no longer show).

## v0.1.23

- **Less memory while browsing:** scrolling far down the results no longer makes Truss use more
  and more memory (two minutes of scrolling used to take it from about 210 MB to 485 MB; it now
  stays around 210-265 MB).
- **Low memory mode removed:** Truss always draws with the graphics card.

## v0.1.22

- **Packs:** packs with nothing to download (a rules page, say) are no longer listed.
- **Top bar:** starts with Browse; the "Truss" title is gone.

## v0.1.21

- **Clone Hero's own look:** when Clone Hero is installed, Truss reads its pictures from the
  game's files (once, then keeps them in its cache until the game updates).
- **Chart preview, as the game draws it:** guitar and drums use Clone Hero's camera, lane
  spacing, strike rings, rails, note sizes and timing, sustains (with rounded ends, glowing while
  held), hit flames, sparks and particles, and its track fade, all taken from the game itself.
  Your note colours apply.
- **Note colors:** guitar and drums show every piece built from the game's own layers, or a
  Highway view playing a demo chart; 6-fret and the other colours use the game's art too. Click
  any part to edit its colour. Profiles can be deleted (to the Recycle Bin, after asking).
- **Settings > Chart preview:** note colour profile, frame rate, and note speed and highway
  length as the game has them (1-100, 20-1000%), following your Clone Hero profile until changed.
- **Settings > Directories:** every folder Truss uses in one place: song folders, pack
  downloads, the Clone Hero folder (found from your songs folder when it's in its usual place),
  and the issue scanner's folders.
- **Setup screen:** new users are asked for these folders when Truss first opens (with any it
  can find filled in); after an update that adds one, it's shown once with the new one marked.
- **Smoother previews:** previews now reach their frame rate on Windows (they ran at about 32
  FPS when set to 60).
- **Previews stop when you change tabs.**
- **Less memory:** the library takes about half the memory it did, and the game's pictures and
  the colour editor's are freed when they're not in use.

## v0.1.20

- **Note colors (Tools):** an editor for Clone Hero colour profiles. Open, change and save the
  profiles in your Colors folder, or start a new one from Clone Hero's defaults. Pick colours
  with a colour picker or hex code for guitar, drums, 6-fret and the other colours. Truss keeps
  a backup of each profile before it first saves over it.
- **Live preview:** guitar and drums play a demo chart on the chart preview's highway in your
  colours, with notes, sustains and strike rings that light up on hits, and a "Star power active"
  toggle. The note sprites are downloaded the first time you open the tab. 6-fret and the other
  colours have a preview you can click to pick a part.

## v0.1.19

- **Game setlists (Packs):** every Guitar Hero and Rock Band game's setlist, DLC and extras
  from the community Master List, each in its own folder in Game Setlists.
- **Install chart by chart:** each game download can now be installed from Chorus (a few charts
  from RhythmVerse), skipping the charts you already have. All 4,316 setlist charts have a
  source; the Google Drive archive is still there as "Download archive".
- **Installed downloads:** a download you already have reads "Installed (N charts)", and buttons
  you can't press are greyed out.
- **Guitar Hero III Explicit Patch:** Apply patch puts the uncensored vocals into the GH3 charts
  you have. Any file it would replace is moved into Truss's cache first, and Revert puts the
  originals back.
- **Packs in wrapper folders** ("Rock Band 3/Rock Band 3/...") unpack one level up; tier
  folders inside packs are kept.
- **Testing:** `TRUSS_CACHE_DIR` gives a second copy of Truss its own cache, alongside
  `TRUSS_CONFIG_DIR` for its settings.

## v0.1.18

- **Repair bad songs (Tools):** reads the badsongs.txt Clone Hero writes after a scan and fixes
  what it can without changing how any chart plays: it shortens chart folder names that are too
  long for Windows, renames misnamed chart files (`note.mid`, `song.chart`…) to `notes.*`,
  writes a missing song.ini or song name, and moves loose duplicates whose notes match exactly
  to the Recycle Bin. It never edits notes, never touches the folders inside packs, and undoes
  any fix that would change a chart's leaderboard hashes. Songs it can't fix are listed with
  the reason (a broken download, a notes file Clone Hero can't read…).
- **Undo any repair:** every repair is remembered (renames, new files, the old song.ini text,
  recycled copies), and Repair history can undo one or all of them.

## v0.1.17

- **Better "already downloaded" marks:** Browse now recognises a chart in your library by its
  chart file, and by its notes, not only by artist, title and charter. A pack's copy with its
  song.ini written differently now shows as downloaded when its notes are identical.
- **Other versions:** a yellow ✓ marks songs where you have a different version of the chart
  (an update, say) but not this one.
- **Merge pack duplicates (Library):** finds charts sitting loose in your songs folder that are
  also in a pack, with notes identical track for track, and moves the loose copies to the
  Recycle Bin after you review them. Nothing inside a pack or any other folder is touched.
  After a pack download, Truss offers the same for that pack's charts.
- **Remove videos (Library):** moves every chart's video background to the Recycle Bin.
- **Packs tab:** each pack shows its own progress bar while it downloads; the downloads side
  panel is gone (the floating downloads button still lists everything).
- **Advanced search updates as you go:** results follow the filters as you fill them in, like
  the main search box.
- **Credits:** Settings > Credits has a Chart Sources section for Chorus Encore, RhythmVerse
  and Custom Songs Central, and the Packs tab links to Custom Songs Central.

## v0.1.16

- **Packs tab:** every chart pack, setlist and full album from Custom Songs Central, newest
  first, with categories and a filter. Click a pack to read its description and download it.
- **Download whole packs:** packs go through the download queue into a folder named after the
  pack, keeping the pack's own folders (tiers and all) as they are. Truss downloads from the
  site's own server, Google Drive (files and folders) and MEGA, and unpacks .zip, .7z and .rar
  for you. The Packs tab has its own downloads panel with progress, Cancel, Retry and Open
  folder.
- **Pack folder:** packs can go to their own folder (Settings > Library folders); if you don't
  set one, they go to your songs folder.
- **See which packs you have:** each pack shows Installed, or how many of its charts you have
  ("12 of 18 charts"), wherever your charts are and however they're organised. Hide installed
  hides the ones you already have.
- **Faster Google Drive folders:** charts in Drive folders download several files at a time
  (RhythmVerse charts too), and Drive folders holding documents or archives now work.
- **Fix:** charts whose song.ini has a stray `[song] =` line now show as downloaded.

## v0.1.15

- **Make your own themes:** Tools > Themes. Start from the theme you're using, set each colour
  with a colour picker (click a swatch), and watch a preview as you go. Save and use it, export
  it as a small .json file to share, or import themes other people made. Your themes are listed
  in Settings > Theme too.
- **Themes can set transparency:** a theme can be solid or frosted glass with its own
  see-through amount, or follow your Transparency setting.
- **See-through up to 100%:** the frosted glass slider now goes all the way.
- **New charts without restarting:** Truss checks Encore and RhythmVerse for new uploads on
  start and every 3 minutes, and refreshes the list when you're at the top of it with nothing
  open. RhythmVerse charts still come straight from rhythmverse.co into your own copy.
- **One look:** the Beta UI is now the only UI, and its switch is gone from Settings.

## v0.1.14

- **Faster start-up:** Truss no longer re-reads every chart's song.ini when it checks your
  library for changes. It only opens the ones that changed, so on a big library the check after
  opening takes about a second instead of several (and much less than before after a restart).
- **Library details:** each instrument now gets its own line, so its Fretwork tier is never
  squeezed out.

## v0.1.13

- **New downloads button:** the downloads bar at the bottom is gone. A small button in the
  bottom-right corner shows overall progress (and the library scan) and opens the downloads list
  over the page; it hides when there's nothing to show.
- **Download notices:** one notice per batch that counts up ("Downloaded 23 charts · 27 to go"),
  and one for failures with Retry. Turn them off in Settings > Downloads.
- **Progress where you're looking:** a chart's row shows a thin bar while it downloads, and the
  Download button in the details becomes a progress bar.
- "Download N" for ticked charts sits at the bottom of the results; "Update to vX" moved to the
  top bar.
- **Star Power path images** now draw notes with CHOpt's own sprites, so they look like CHOpt's.

## v0.1.12

- **Star Power paths:** a new tool (first in Tools) that works out the best Star Power path
  for a chart in your library, like CHOpt, and draws it. It's a Rust port of CHOpt 1.19 built
  into Truss, so nothing else needs installing, and its results match CHOpt's. Clone Hero
  scoring (standard and precision) for guitar, bass, rhythm, keys and co-op, with squeeze,
  early whammy, video calibration, speed and lefty options, and Save image.
- **Library details:** click a chart on the Library page to open its details below it: album
  art, song info, difficulties with Fretwork tiers, a preview played from your own copy, Open
  folder, and the leaderboard.
- **Difficulty graphs:** the details show Fretwork's difficulty-over-the-song graph (the same
  one as Truss Index), with the values under the mouse.
- Truss now opens inside the screen's usable area instead of partly under the taskbar.

## v0.1.11

- **Library shows instantly:** Truss remembers your library between runs, so "in your library"
  ticks and the Library page are ready as soon as it opens. It still rescans in the background to
  pick up changes.
- **Scan progress:** a progress bar at the bottom of the window shows how far a library scan has
  got.

## v0.1.10

- **Coloured names:** song names, artists and charters show the colours and bold/italic that
  charters gave them for Clone Hero (on the Library page, and wherever a chart's own text has
  them). Turn it off in Settings.
- **Runs on any Windows PC:** Truss no longer needs the Visual C++ Redistributable installed.
- Fixed charts losing their "in your library" tick when they finished downloading while Truss
  was still scanning the library at start-up.

## v0.1.9

- **Sharper chart preview:** the whole fret row fits with room to spare, the highway and notes
  are smooth instead of grainy, notes fade in at the far end instead of flashing, and the
  preview has a proper rounded border.
- **No downloading charts you already have:** previews, leaderboards and Fretwork tiers read
  the copy in your library (RhythmVerse and Encore charts), so they start instantly.
  RhythmVerse charts you have show their leaderboard and tiers without clicking Find scores.

## v0.1.8

- **Sort the Library:** a Sort menu on the Library page (artist, song, charter, recently added,
  oldest added) and an Added column with the date each chart arrived. Click Added to switch
  between newest and oldest first. Your choice is remembered.
- **Faster album art:** covers you've seen before are saved on your PC and show up instantly
  at start-up, when you search again and when you scroll back, instead of downloading again.

## v0.1.7

- **More Fretwork search filters** (Advanced search, Encore charts only): difficulty tier,
  harder or easier than the chart's listed difficulty, hand movement (low / medium / high),
  pacing (steady or with hard spikes), and for drums kick speed and a double-kick tier. Hover
  the ⓘ next to each for what it means.
- **Advanced search reworked:** Song, Chart and Fretwork in their own cards with Features
  below, easier-to-see Exact / Exclude checkboxes.
- **RhythmVerse in Advanced search:** its charts are included when you only use filters its
  chart list has (name, artist, album, genre, year, charter, length, date); otherwise a note
  says why they're left out. Reset now goes back to the normal results.
- **See-through slider** for frosted glass (Settings > Appearance).
- **Select all** skips charts you already have.
- **Changelog** in Settings > Updates.
- Album art keeps loading after scrolling far down and back (covers load nearest-first, a few
  at a time, and retry if a download fails).
- Scrolling far down no longer turns into a long run of only RhythmVerse charts.

## v0.1.6

- **Frosted glass (beta, Windows):** Settings > Appearance > Transparency. The window blurs and
  tints whatever is behind it. Takes effect after a restart; not available in low memory mode.
- **New defaults for new installs:** Beta UI on, Fretwork tiers shown next to difficulties,
  frosted glass on, background videos off. If you've already changed these, your choices are
  kept.
- A settings file saved with a byte-order mark (e.g. edited in PowerShell or Notepad) is now
  read instead of being ignored.

## v0.1.5

- **Themed taskbar icon:** pinned Truss buttons and Truss shortcuts on the desktop and in the
  Start menu now change colour with the theme. (The icon of `truss.exe` itself can't change.)
- **More RhythmVerse charts download:** charts whose link points back to their own RhythmVerse
  page used to say "open the link"; they now download in Truss.
- **Clearer errors:** when a chart's Google Drive, MediaFire, direct or Encore link is dead,
  Truss says the chart is no longer available instead of showing a raw HTTP error.

## v0.1.4

- **New themes:** Kusha (blue) and Nick (purple).
- **Themed window icon:** the window and taskbar icon recolour to match the theme.
- **Removed tools:** Art Studio, Lyrics and Video Sync. Tools now holds the Scene Switcher.
  The Library page still shows which charts have lyrics.

## v0.1.3

- **Leaderboards:** the top 50 Clone Hero scores for the selected chart, for Encore and
  RhythmVerse charts (RhythmVerse charts need a click on "Find scores").
- **Fretwork tiers:** hover a difficulty to see where the chart lands on Fretwork's scale, or
  show them next to every difficulty (Settings > Appearance).
- **Clickable details:** click an artist, album, genre, year or charter to search for it.
- **Small windows:** album art scales down, details are more compact, and the list and top
  bar fit narrow windows.
- Buttons and links no longer get cut off, and tooltips have a solid background.
- **Credits:** a new section at the bottom of Settings.

## v0.1.2

- The local RhythmVerse chart list is no longer rebuilt from scratch when something goes
  wrong: it's backed up after each update and restored from the backup if damaged, and a
  list another copy of Truss is using is waited for instead of being deleted.

## v0.1.1

- **Beta UI:** a quieter look across the app (Settings > Appearance), with text tabs,
  hairline dividers, muted secondary text and a slimmer selected-row highlight, in the
  colours of the current theme.

## v0.1.0

- First release: search Chorus Encore (and RhythmVerse) and download charts straight into your
  Clone Hero / YARG songs folder, with chart preview, a Library page, the OBS Scene Switcher,
  and automatic updates.
