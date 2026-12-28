// SPDX-License-Identifier: GPL-3.0-only

use super::archive::Download;
use super::*;

struct Game {
    dir: tempfile::TempDir,
    installed: Installed,
    mods: Mods,
}

const ENTRY: &str = r#"{"page":"unreal-tournament/mutators/A/a_1.html","name":"NAME",
    "kind":"mutator","author":"","date":"","description":""}"#;

impl Game {
    fn new() -> Self {
        Game::with("ut99")
    }

    fn with(game: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("user");
        let executable = dir.path().join("Game.app/Contents/MacOS/Game");
        for (file, text) in [
            ("user/Maps/DM-Stock.unr", "stock"),
            ("user/System/User.ini", "mine"),
            ("Game.app/Contents/MacOS/System/Botpack.u", "botpack"),
        ] {
            let file = dir.path().join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        let mods = Mods::new(&dir.path().join("deck16"));
        Game {
            installed: Installed {
                game: game.into(),
                version: None,
                complete: true,
                running: false,
                needs_key: false,
                takes_key: false,
                tried: None,
                extras: Vec::new(),
                place: Place {
                    install_dir: dir.path().to_owned(),
                    data_dir,
                    executable,
                    settings: None,
                },
            },
            mods,
            dir,
        }
    }

    /// Puts a mod into the library the way a download gets there.
    fn have(&self, name: &str, files: &[(&str, &str)]) -> String {
        let files: Vec<(&str, &[u8])> = files.iter().map(|(n, t)| (*n, t.as_bytes())).collect();
        self.have_bytes(name, &files)
    }

    fn have_bytes(&self, name: &str, files: &[(&str, &[u8])]) -> String {
        let bytes = umod::tests::package(files);
        let file = self.dir.path().join("download");
        fs::write(&file, &bytes).unwrap();
        let download = download(&bytes, name);
        self.mods
            .take_in(
                &self.installed.game,
                &serde_json::from_str(&ENTRY.replace("NAME", name)).unwrap(),
                &download,
                &file,
                &Cancel::default(),
                &mut |_| (),
            )
            .unwrap();
        download.sha1
    }

    fn on(&self, id: &str) -> Vec<Conflict> {
        self.mods
            .switch(&self.installed, id, true, false)
            .unwrap()
            .conflicts
    }

    fn off(&self, id: &str) {
        self.mods.switch(&self.installed, id, false, false).unwrap();
    }

    fn view(&self) -> View {
        self.mods.view(std::slice::from_ref(&self.installed))
    }

    fn shown(&self, id: &str) -> Shown {
        self.view()
            .mods
            .into_iter()
            .find(|one| one.id == id)
            .unwrap()
    }

    /// Every file of the game with its content.
    fn files(&self) -> Vec<(String, String)> {
        let mut files = Vec::new();
        sort::walk(&self.installed.place.data_dir, &mut |path| {
            let name = path.strip_prefix(&self.installed.place.data_dir).unwrap();
            files.push((
                name.to_string_lossy().replace('\\', "/"),
                fs::read_to_string(path).unwrap(),
            ));
        });
        files
    }

    fn file(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.installed.place.data_dir.join(name)).ok()
    }
}

fn sha1(bytes: &[u8]) -> String {
    let mut hasher = Context::new(&SHA1_FOR_LEGACY_USE_ONLY);
    hasher.update(bytes);
    hex(hasher.finish().as_ref())
}

fn download(bytes: &[u8], name: &str) -> Download {
    Download {
        title: String::new(),
        file: format!("{name}.umod"),
        size: bytes.len() as u64,
        sha1: sha1(bytes),
        files: Vec::new(),
        needs: vec!["Botpack".into(), "ChaosUT".into()],
        addresses: vec![
            "https://one.example/x".into(),
            "https://two.example/x".into(),
        ],
        md5: None,
        sha256: None,
    }
}

#[test]
fn on_and_off_leave_the_game_as_it_was() {
    let game = Game::new();
    let before = game.files();
    let id = game.have(
        "Cool",
        &[
            ("System\\Cool.u", "code"),
            ("System\\Cool.ini", "a=1"),
            ("Maps\\DM-Cool.unr", "map"),
            ("readme.txt", "by me"),
        ],
    );
    assert_eq!(game.files(), before, "fetching changes nothing in the game");
    assert_eq!(game.on(&id), []);
    assert_eq!(game.file("System/Cool.u").as_deref(), Some("code"));
    let shown = game.shown(&id);
    assert!(shown.on && !shown.broken && shown.readme);
    assert_eq!(shown.maps, ["DM-Cool"]);
    assert_eq!(shown.needs, ["ChaosUT"], "Botpack is in the program");
    assert_eq!(game.mods.readme(&id).as_deref(), Some("by me"));
    assert_eq!(game.mods.readme("../../user/System"), None);

    // What the user set stays with the mod.
    fs::write(game.installed.place.data_dir.join("System/Cool.ini"), "a=2").unwrap();
    game.off(&id);
    assert_eq!(game.files(), before);
    game.on(&id);
    assert_eq!(game.file("System/Cool.ini").as_deref(), Some("a=2"));

    // Something is missing, and comes back.
    fs::remove_file(game.installed.place.data_dir.join("System/Cool.u")).unwrap();
    assert!(game.shown(&id).broken);
    game.on(&id);
    assert!(!game.shown(&id).broken);

    game.mods.remove(Some(&game.installed), &id).unwrap();
    assert_eq!(game.files(), before);
    assert_eq!(game.view().mods, []);
    assert!(!game.dir.path().join("deck16/mods").join(&id).exists());
}

#[test]
fn what_the_game_has_is_never_replaced_or_removed() {
    let game = Game::new();
    let before = game.files();
    let id = game.have(
        "Old",
        &[
            ("System\\botpack.u", "an old botpack"),
            ("Maps\\dm-stock.unr", "stock"),
            ("Maps\\DM-Old.unr", "old"),
        ],
    );
    game.on(&id);
    let shown = game.shown(&id);
    assert_eq!(shown.kept, ["botpack.u"]);
    assert!(!shown.broken);
    assert_eq!(game.files().len(), before.len() + 1);
    game.off(&id);
    assert_eq!(game.files(), before);

    // Somebody puts another file where ours was.
    game.on(&id);
    let ours = game.installed.place.data_dir.join("Maps/DM-Old.unr");
    fs::write(&ours, "mine now").unwrap();
    game.off(&id);
    assert_eq!(game.file("Maps/DM-Old.unr").as_deref(), Some("mine now"));
}

#[test]
fn the_same_file_is_shared_and_a_different_one_is_a_conflict() {
    let game = Game::new();
    let before = game.files();
    let a = game.have("A", &[("System\\A.u", "a"), ("Textures\\T.utx", "t")]);
    let b = game.have("B", &[("System\\B.u", "b"), ("Textures\\t.UTX", "t")]);
    let c = game.have("C", &[("System\\C.u", "c"), ("Textures\\T.utx", "other")]);
    assert_eq!(game.on(&a), []);
    assert_eq!(game.on(&b), []);
    // The one that brought it goes; the other still needs it.
    game.off(&a);
    assert_eq!(game.file("Textures/T.utx").as_deref(), Some("t"));
    assert!(!game.shown(&b).broken);

    let conflicts = game.on(&c);
    assert_eq!(conflicts.len(), 1);
    assert_eq!((&conflicts[0].id, conflicts[0].name.as_str()), (&b, "B"));
    assert_eq!(conflicts[0].files, ["T.utx"]);
    assert!(!game.shown(&c).on);
    assert_eq!(game.file("System/C.u"), None);

    let outcome = game.mods.switch(&game.installed, &c, true, true).unwrap();
    assert!(outcome.conflicts.is_empty());
    assert!(game.shown(&c).on && !game.shown(&b).on);
    assert_eq!(game.file("Textures/T.utx").as_deref(), Some("other"));
    assert_eq!(game.file("System/B.u"), None);
    game.off(&c);
    assert_eq!(game.files(), before);
}

#[test]
fn a_set_brings_back_what_was_on() {
    let game = Game::new();
    let before = game.files();
    let a = game.have("A", &[("System\\A.u", "a")]);
    let b = game.have("B", &[("System\\B.u", "b")]);
    let c = game.have("C", &[("System\\C.u", "c")]);
    game.on(&a);
    game.on(&b);
    game.mods.keep_set("ut99", " Friday ").unwrap();
    game.mods.use_set(&game.installed, None).unwrap();
    assert_eq!(game.files(), before);
    game.on(&c);
    game.mods.use_set(&game.installed, Some("Friday")).unwrap();
    let on = |id: &str| game.shown(id).on;
    assert!(on(&a) && on(&b) && !on(&c));
    assert!(game.mods.use_set(&game.installed, Some("nothing")).is_err());

    // A mod that goes is in no set any more.
    game.mods.remove(Some(&game.installed), &a).unwrap();
    assert_eq!(game.view().sets[0].mods, std::slice::from_ref(&b));
    game.mods.remove(Some(&game.installed), &b).unwrap();
    assert_eq!(game.view().sets, []);
    game.mods.all_off(&game.installed).unwrap();
    assert_eq!(game.files(), before);
}

#[test]
fn nothing_changes_while_the_game_runs() {
    let mut game = Game::new();
    let id = game.have("A", &[("System\\A.u", "a")]);
    game.installed.running = true;
    let refused = game.mods.switch(&game.installed, &id, true, false);
    assert!(matches!(refused, Err(ModError::Running(_))));
    assert!(game.mods.remove(Some(&game.installed), &id).is_err());
    assert!(!game.shown(&id).on);
}

#[test]
fn files_that_want_to_go_elsewhere_do_not() {
    let game = Game::new();
    let id = game.have("A", &[("..\\..\\evil.u", "x"), ("System\\A.u", "a")]);
    let shown = game.shown(&id);
    assert_eq!(shown.folders, BTreeMap::from([("System".to_owned(), 1)]));
}

#[test]
fn a_download_counts_only_with_its_checksum() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("x");
    let wanted = download(b"the right file", "x");
    let load = |open: Open, cancel: &Cancel| load(&wanted, &to, cancel, open, &mut |_| ());
    let good: Open = &|_| Ok(Box::new(&b"the right file"[..]));
    load(good, &Cancel::default()).unwrap();
    assert_eq!(fs::read(&to).unwrap(), b"the right file");

    // The first store has something else, the second the right one.
    let second: Open = &|address| {
        Ok(Box::new(if address.contains("one") {
            &b"another file"[..]
        } else {
            &b"the right file"[..]
        }))
    };
    load(second, &Cancel::default()).unwrap();
    let wrong: Open = &|_| Ok(Box::new(&b"another file"[..]));
    assert!(matches!(
        load(wrong, &Cancel::default()),
        Err(ModError::WrongFile)
    ));
    let endless: Open = &|_| Ok(Box::new(io::repeat(7)));
    assert!(matches!(
        load(endless, &Cancel::default()),
        Err(ModError::WrongFile)
    ));
    let cancel = Cancel::default();
    cancel.now();
    assert!(matches!(load(endless, &cancel), Err(ModError::Cancelled)));
}

#[test]
fn a_download_without_anything_for_the_game_says_so() {
    let game = Game::new();
    let bytes = umod::tests::package(&[("readme.txt", b"hello")]);
    let file = game.dir.path().join("download");
    fs::write(&file, &bytes).unwrap();
    let entry = serde_json::from_str(ENTRY).unwrap();
    let error = game
        .mods
        .take_in(
            "ut99",
            &entry,
            &download(&bytes, "x"),
            &file,
            &Cancel::default(),
            &mut |_| (),
        )
        .unwrap_err();
    assert_eq!(error.code(), "mod-empty");
    // And leaves nothing lying about.
    assert_eq!(
        fs::read_dir(game.dir.path().join("deck16"))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn a_mod_with_a_menu_of_its_own_starts_with_its_settings() {
    let mut game = Game::new();
    let system = game.installed.place.data_dir.join("System");
    let mine = "[Engine.Engine]\r\nConsole=UTMenu.UTConsole\r\n[URL]\r\nClass=Botpack.TMale1\r\n";
    let user = "[DefaultPlayer]\r\nClass=Botpack.TMale1\r\n[Engine.Input]\r\nW=MoveForward\r\n";
    fs::write(system.join("Game.ini"), mine).unwrap();
    fs::write(system.join("User.ini"), user).unwrap();
    game.installed.place.settings = Some(system.join("Game.ini"));
    let before = game.files();
    let id = game.have(
        "Tactical Ops",
        &[
            (
                "System\\Ops.ini",
                "[Engine.Engine]\nConsole=OpsMenu.Console\n[URL]\nClass=Ops.Player\n",
            ),
            ("System\\OpsMenu.u", "menu"),
            ("System\\Ops.u", "ops"),
        ],
    );
    game.on(&id);
    assert!(game.shown(&id).own_start);
    let start = game.mods.start(&id, &game.installed.place);
    let start = start.unwrap().unwrap();
    assert_eq!(start.arguments, ["-ini=Ops.ini", "-userini=OpsUser.ini"]);
    assert!(start.settings.ends_with("System/Ops.ini"));
    let keys = game.file("System/OpsUser.ini").unwrap();
    assert!(keys.contains("Class=Ops.Player") && keys.contains("W=MoveForward"));
    // What is changed in it comes back with it, and the game stays clean.
    fs::write(system.join("OpsUser.ini"), keys.replace("W=", "E=")).unwrap();
    game.off(&id);
    assert_eq!(game.files(), before);
    game.on(&id);
    game.mods.start(&id, &game.installed.place).unwrap();
    let keys = game.file("System/OpsUser.ini").unwrap();
    assert!(keys.contains("E=MoveForward"));
    game.off(&id);
    assert_eq!(game.files(), before);
}

#[test]
fn a_mod_that_is_a_game_of_its_own_gets_its_folder() {
    let game = Game::new();
    let before = game.files();
    let id = game.have(
        "Swarm",
        &[
            ("Swarm\\UT2K4Mod.ini", "[Mod]"),
            ("Swarm\\Maps\\Story maps\\AO-One.unr", "m"),
            ("Swarm\\System\\Default.ini", "own"),
        ],
    );
    assert_eq!(
        game.mods.start(&id, &game.installed.place).unwrap(),
        None,
        "it is not on yet"
    );
    game.on(&id);
    let start = game.mods.start(&id, &game.installed.place);
    let start = start.unwrap().unwrap();
    assert_eq!(start.arguments, ["-mod=Swarm"]);
    assert!(start.settings.ends_with("Swarm/System/Swarm.ini"));
    let shown = game.shown(&id);
    assert!(shown.own_start && !shown.broken);
    assert!(
        shown.maps.is_empty(),
        "the game cannot start them without it"
    );
    assert_eq!(
        game.file("Swarm/System/Default.ini").as_deref(),
        Some("own")
    );
    game.off(&id);
    assert_eq!(game.files(), before);
    assert!(!game.installed.place.data_dir.join("Swarm").exists());
}

#[test]
fn what_the_game_wrote_for_a_mod_goes_with_it_and_nothing_else() {
    let game = Game::new();
    let before = game.files();
    let id = game.have(
        "Ball",
        &[
            ("Ball\\UT2K4Mod.ini", "[Mod]"),
            ("Ball\\Maps\\DB-Cube.unr", "m"),
            ("Ball\\System\\Default.ini", "own"),
        ],
    );
    let folder = game.installed.place.data_dir.join("Ball");
    let write = |name: &str| {
        let file = folder.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, name).unwrap();
    };
    // The list comes back by itself, what somebody set does not.
    game.on(&id);
    for name in ["System/db-cube.ucl", "System/BallUser.ini"] {
        write(name);
    }
    game.off(&id);
    assert_eq!(game.file("Ball/System/db-cube.ucl"), None);
    assert!(game.file("Ball/System/BallUser.ini").is_some());
    // All the game wrote goes with the mod, also when it was off.
    for name in ["System/Ball.ini", "System/Ball.log"] {
        write(name);
    }
    game.mods.remove(Some(&game.installed), &id).unwrap();
    assert_eq!(game.files(), before);
    assert!(!folder.exists());
    // What somebody made there stays.
    let id = game.have(
        "Ball",
        &[
            ("Ball\\UT2K4Mod.ini", "[Mod]"),
            ("Ball\\Maps\\DB-Cube.unr", "m"),
        ],
    );
    game.on(&id);
    let mine = [
        "ScreenShots/Shot00001.bmp",
        "Demos/final.demo4",
        "Saves/Slot1.uvx",
        "Maps/DB-Mine.unr",
        "System/DB-Mine.ucl",
        "System/Mine.ini",
    ];
    for name in mine.into_iter().chain(["System/Ball.ini"]) {
        write(name);
    }
    game.mods.remove(Some(&game.installed), &id).unwrap();
    for name in mine {
        assert_eq!(game.file(&format!("Ball/{name}")).as_deref(), Some(name));
    }
    assert_eq!(game.file("Ball/System/Ball.ini"), None);
}

#[test]
fn the_lists_the_game_wrote_for_figures_go_with_them() {
    let game = Game::with("ut2004");
    let write = |name: &str, text: &str| {
        let file = game.installed.place.data_dir.join("System").join(name);
        fs::write(file, text).unwrap();
    };
    write("CacheRecords.ucl", "of the game");
    write("Hats.ucl", "there before");
    write("Mine.ucl", "of somebody else");
    let before = game.files();
    let figures = |name: &str| {
        game.have(
            name,
            &[
                ("System\\FigureFX.u", "hats"),
                ("System\\Runtime.u", "moves"),
                ("System\\Runtime.ucl", "brought"),
                ("System\\Hats.u", "more hats"),
                ("Textures\\CacheRecords.utx", "a name to fear"),
                ("readme.txt", name),
            ],
        )
    };
    let id = figures("One");
    game.on(&id);
    write("figurefx.ucl", "written by the game");
    game.off(&id);
    assert_eq!(game.files(), before);
    game.on(&id);
    write("FigureFX.ucl", "written by the game");
    game.mods.remove(Some(&game.installed), &id).unwrap();
    assert_eq!(game.files(), before);

    // Two with the same package: the list stays until the last one goes.
    let id = figures("One");
    let other = game.have(
        "Two",
        &[("System\\FigureFX.u", "hats"), ("System\\Two.u", "two")],
    );
    game.on(&id);
    write("FigureFX.ucl", "written by the game");
    game.on(&other);
    game.off(&id);
    assert!(game.file("System/FigureFX.ucl").is_some());
    game.off(&other);
    assert_eq!(game.files(), before);
}

#[test]
fn only_unreal_tournament_2004_writes_such_lists() {
    let game = Game::with("ut2003");
    let id = game.have("One", &[("System\\FigureFX.u", "hats")]);
    game.on(&id);
    let list = game.installed.place.data_dir.join("System/FigureFX.ucl");
    fs::write(&list, "of somebody").unwrap();
    game.off(&id);
    assert!(list.is_file());
}

#[test]
fn a_mod_of_the_users_own_comes_in_and_goes_again() {
    let game = Game::new();
    let before = game.files();
    let bring = |name: &str, files: Vec<PathBuf>, packed| {
        let own = Own {
            game: "ut99".into(),
            name: name.into(),
            files,
            packed,
            folders: Vec::new(),
            sure: false,
        };
        let taken = game
            .mods
            .bring(&own, &["ut99"], &Cancel::default(), &mut |_| ());
        taken.unwrap()
    };
    // A package in a package in a package.
    let map = umod::tests::package(&[("Maps\\DM-Mine.unr", b"map"), ("Textures\\Mine.utx", b"t")]);
    let inner = umod::tests::package(&[("deep\\map.umod", &map)]);
    let outer = umod::tests::package(&[("more.umod", &inner), ("readme.txt", b"hello")]);
    let file = game.dir.path().join("Mine.umod");
    fs::write(&file, &outer).unwrap();
    let taken = bring("Mine", vec![file.clone()], true);
    assert!(taken.fresh);
    let shown = game.shown(&taken.id);
    assert_eq!((shown.entry.kind, shown.maps.len()), (Kind::Map, 1));
    assert_eq!(shown.entry.page, format!("{OWN_PAGE}{}", taken.id));
    assert!(game.on(&taken.id).is_empty());
    assert_eq!(game.file("Maps/DM-Mine.unr").as_deref(), Some("map"));
    assert!(!bring("Mine", vec![file.clone()], true).fresh);
    // Files as they lie there, which stay there.
    let loose = game.dir.path().join("Shiny.utx");
    fs::write(&loose, "skin").unwrap();
    let skin = bring("Shiny", vec![loose.clone()], false);
    assert_eq!(game.shown(&skin.id).entry.kind, Kind::Skin);
    game.on(&skin.id);
    assert_eq!(game.file("Textures/Shiny.utx").as_deref(), Some("skin"));
    for id in [taken.id, skin.id] {
        game.mods.remove(Some(&game.installed), &id).unwrap();
    }
    assert_eq!(game.files(), before);
    assert!(file.is_file() && loose.is_file());
}

#[test]
fn what_the_files_prove_wins_over_the_index_but_moves_nothing() {
    let entry = |game: &str| {
        Some(Entry {
            page: "page".into(),
            name: "Killbox".into(),
            kind: Kind::Map,
            author: "Somebody".into(),
            date: String::new(),
            description: String::new(),
            picture: None,
            game: Some(game.into()),
            link: None,
            source: None,
        })
    };
    let mut own = Own {
        game: "ut99".into(),
        name: "killbox".into(),
        files: Vec::new(),
        packed: true,
        folders: Vec::new(),
        sure: true,
    };
    let game = |own: &Own, games: &[&str]| of_index(entry("unreal"), own, games)?.game;
    let both = ["unreal", "ut99"];
    assert_eq!(game(&own, &both).as_deref(), Some("ut99"));
    // The rest of what the index knows stays.
    let known = of_index(entry("unreal"), &own, &both).unwrap();
    assert_eq!(
        (known.name.as_str(), known.author.as_str()),
        ("Killbox", "Somebody")
    );
    assert_eq!(game(&own, &["unreal"]).as_deref(), Some("unreal"));
    assert_eq!(game(&own, &["ut2004"]), None);
    own.sure = false;
    assert_eq!(game(&own, &both).as_deref(), Some("unreal"));

    // What is in the library stays with its game, however it comes again.
    let here = Game::new();
    let file = here.dir.path().join("Mine.umod");
    fs::write(
        &file,
        umod::tests::package(&[("Maps\\DM-Mine.unr", b"map")]),
    )
    .unwrap();
    own.files = vec![file];
    own.game = "unreal".into();
    let cancel = Cancel::default();
    let first = here.mods.bring(&own, &both, &cancel, &mut |_| ()).unwrap();
    own.game = "ut99".into();
    own.sure = true;
    let again = here.mods.bring(&own, &both, &cancel, &mut |_| ()).unwrap();
    assert_eq!((first.fresh, again.fresh), (true, false));
    assert_eq!((again.id, again.game.as_str()), (first.id, "unreal"));
}

#[test]
fn maps_on_a_disc_come_into_the_library() {
    let game = Game::new();
    let before = game.files();
    let pack = |kind: &str, from: &Path, to: &Path| {
        let done = std::process::Command::new("tar")
            .args(["--format", kind, "-cf"])
            .arg(to)
            .arg("-C")
            .arg(from)
            .arg(".")
            .status();
        assert!(done.is_ok_and(|status| status.success()));
    };
    // A map in a ZIP on a disc, and one that lies beside it as it is.
    let dir = game.dir.path().join("disc");
    fs::create_dir_all(dir.join("in/Maps")).unwrap();
    fs::write(dir.join("in/Maps/DM-Packed.unr"), "packed").unwrap();
    fs::create_dir_all(dir.join("on/More")).unwrap();
    pack("zip", &dir.join("in"), &dir.join("on/More/packed.zip"));
    fs::write(dir.join("on/DM-Loose.unr"), "loose").unwrap();
    let image = game.dir.path().join("maps.iso");
    pack("iso9660", &dir.join("on"), &image);
    fs::remove_dir_all(&dir).unwrap();
    let own = Own {
        game: "ut99".into(),
        name: "maps".into(),
        files: vec![image.clone()],
        packed: true,
        folders: Vec::new(),
        sure: false,
    };
    let taken = game
        .mods
        .bring(&own, &["ut99"], &Cancel::default(), &mut |_| ())
        .unwrap();
    let shown = game.shown(&taken.id);
    // Two maps are a pack of maps.
    assert_eq!((shown.entry.kind, shown.maps.len()), (Kind::Pack, 2));
    assert!(game.on(&taken.id).is_empty());
    assert_eq!(game.file("Maps/DM-Packed.unr").as_deref(), Some("packed"));
    assert_eq!(game.file("Maps/DM-Loose.unr").as_deref(), Some("loose"));
    game.mods.remove(Some(&game.installed), &taken.id).unwrap();
    assert_eq!(game.files(), before);
    assert!(image.is_file(), "the disc stays");
}

#[test]
fn a_mod_in_a_setup_for_windows_comes_in_and_goes_again() {
    let setups = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/setups");
    for setup in ["lzma-ansi.exe", "bzip2-solid-unicode.exe"] {
        let mut game = Game::new();
        game.installed.game = "ut2004".into();
        let before = game.files();
        // By itself, and in an archive beside something else.
        let file = game.dir.path().join("cool24w.exe");
        fs::copy(setups.join(setup), &file).unwrap();
        let packed = game.dir.path().join("cool.umod");
        let bytes = fs::read(&file).unwrap();
        fs::write(&packed, umod::tests::package(&[("cool24w.exe", &bytes)])).unwrap();
        for file in [file, packed] {
            let own = Own {
                game: "ut2004".into(),
                name: "cool24w".into(),
                files: vec![file.clone()],
                packed: true,
                folders: Vec::new(),
                sure: false,
            };
            let taken = game
                .mods
                .bring(&own, &["ut2004"], &Cancel::default(), &mut |_| ())
                .unwrap();
            let shown = game.shown(&taken.id);
            // It says itself what it is called.
            assert_eq!(shown.entry.name, "Cool", "{setup}");
            assert_eq!(shown.entry.kind, Kind::Gametype, "{setup}");
            assert!(shown.own_start, "{setup}");
            assert!(game.on(&taken.id).is_empty());
            assert!(game.file("Cool/Maps/DM-Cool.ut2").is_none(), "no text");
            let data = &game.installed.place.data_dir;
            let there = |name: &str| data.join(name).is_file();
            assert!(there("Cool/Maps/DM-Cool.ut2") && there("Cool/System/Cool.u"));
            // Neither the plugin of the setup nor what it lays elsewhere.
            assert!(!there("System/junk.u") && !there("System/skin.dll"));
            game.mods.remove(Some(&game.installed), &taken.id).unwrap();
            assert_eq!(game.files(), before, "{setup}");
            assert!(!data.join("Cool").exists(), "{setup}");
            assert!(file.is_file(), "the setup stays");
        }
    }
}

#[test]
fn a_library_that_names_a_game_twice_is_still_read() {
    let game = Game::new();
    let id = game.have("Twice", &[("Maps\\DM-Twice.unr", "map")]);
    let file = game.dir.path().join("deck16").join(DIR_NAME).join(FILE);
    let text = fs::read_to_string(&file).unwrap();
    let twice = text.replacen(
        "\"game\": \"ut99\",",
        "\"game\": \"ut99\", \"game\": \"ut99\",",
        1,
    );
    assert_ne!(text, twice);
    fs::write(&file, twice).unwrap();
    assert_eq!(game.shown(&id).entry.name, "Twice");
}

/// The documents of a game in a Windows folder of its own.
#[cfg(target_os = "macos")]
fn in_wine(game: &str) -> (Game, PathBuf) {
    let mut game = Game::with(game);
    let prefix = game.dir.path().join("windows/own");
    let folder = prefix.join("drive_c/Games/Own");
    let documents = prefix.join("drive_c/users/somebody/Documents");
    fs::create_dir_all(&documents).unwrap();
    fs::create_dir_all(prefix.join("drive_c/users/Public/Documents")).unwrap();
    for own in [
        "UTGame/CookedPC/Maps/DM-Deck.ut3",
        "UnrealTournament/Content/Paks/UnrealTournament-WindowsNoEditor.pak",
        "Binaries/Game.exe",
    ] {
        let own = folder.join(own);
        fs::create_dir_all(own.parent().unwrap()).unwrap();
        fs::write(own, "the game's").unwrap();
    }
    let place = &mut game.installed.place;
    place.install_dir = folder.clone();
    place.data_dir = folder.clone();
    place.executable = folder.join("Binaries/Game.exe");
    (game, documents)
}

#[cfg(target_os = "macos")]
fn own(game: &str, dir: &Path, files: &[(&str, Vec<u8>)]) -> Own {
    let files = files.iter().map(|(name, bytes)| {
        let file = dir.join(name);
        fs::write(&file, bytes).unwrap();
        file
    });
    Own {
        game: game.to_owned(),
        name: "Mine".into(),
        files: files.collect(),
        packed: false,
        folders: Vec::new(),
        sure: false,
    }
}

#[cfg(target_os = "macos")]
#[test]
fn mods_for_ut3_go_into_the_documents() {
    let (game, documents) = in_wine("ut3");
    let before = game.files();
    let files = [
        ("DM-New.ut3", b"map".to_vec()),
        ("DM-New_Art.ut3", b"its art".to_vec()),
        ("DM-Deck.ut3", b"another deck".to_vec()),
        ("UTNew.ini", b"[DM-New UTUIDataProvider_MapInfo]".to_vec()),
        ("New.int", b"text".to_vec()),
    ];
    let own = own("ut3", game.dir.path(), &files);
    let cancel = Cancel::default();
    let taken = game
        .mods
        .bring(&own, &["ut3"], &cancel, &mut |_| ())
        .unwrap();
    assert_eq!(game.on(&taken.id), []);
    let tree = documents.join("My Games/Unreal Tournament 3/UTGame");
    for laid in [
        "Published/CookedPC/CustomMaps/DM-New.ut3",
        "Published/CookedPC/CustomMaps/DM-New_Art.ut3",
        "Config/UTNew.ini",
        "Localization/INT/New.int",
    ] {
        assert!(tree.join(laid).is_file(), "{laid}");
    }
    let shown = game.shown(&taken.id);
    assert_eq!(shown.maps, ["DM-Deck", "DM-New"]);
    assert_eq!(shown.kept, ["DM-Deck.ut3"], "the game has one");
    assert!(!shown.broken);
    assert_eq!(game.files(), before, "nothing in the folder of the game");
    // What the game writes beside a map goes with it.
    let note = tree.join("Published/CookedPC/CustomMaps/DM-New.ini");
    fs::write(
        &note,
        "[DM-New UTUIDataProvider_MapInfo]\r\nMapName=DM-New\r\n",
    )
    .unwrap();
    game.off(&taken.id);
    let mut left = 0;
    sort::walk(&tree, &mut |_| left += 1);
    assert_eq!(left, 0);
    assert!(!tree.join("Published").exists());
}

#[cfg(target_os = "macos")]
#[test]
fn figures_for_ut3_bring_their_settings_and_leave_those_of_the_game() {
    let (game, documents) = in_wine("ut3");
    let tree = documents.join("My Games/Unreal Tournament 3/UTGame");
    let own = tree.join("Config/UTCustomChar.ini");
    fs::create_dir_all(own.parent().unwrap()).unwrap();
    fs::write(&own, "the game's").unwrap();
    let id = game.have_bytes(
        "Robots",
        &[
            (
                "CustomChars\\Robots\\UTCustomChar.ini",
                b"+Characters=(robot)",
            ),
            ("CustomChars\\Robots.upk", b"figures"),
            ("Script\\UTFamilyInfo_Robot.u", b"code"),
            // One that is meant to replace the settings of the game.
            ("Config\\UTCustomChar.ini", b"another"),
        ],
    );
    assert_eq!(game.on(&id), []);
    let read = |file: &str| fs::read_to_string(tree.join(file)).ok();
    let settings = "Published/CookedPC/CustomChars/Robots/UTCustomChar.ini";
    assert_eq!(read(settings).as_deref(), Some("+Characters=(robot)"));
    for laid in [
        "Published/CookedPC/CustomChars/Robots.upk",
        "Published/CookedPC/Script/UTFamilyInfo_Robot.u",
    ] {
        assert!(tree.join(laid).is_file(), "{laid}");
    }
    assert_eq!(fs::read_to_string(&own).unwrap(), "the game's");
    game.off(&id);
    assert!(!tree.join("Published").exists());
    assert_eq!(fs::read_to_string(&own).unwrap(), "the game's");
}

#[cfg(target_os = "macos")]
#[test]
fn a_dropped_folder_for_ut3_keeps_its_places() {
    let (game, documents) = in_wine("ut3");
    let folder = game.dir.path().join("Robots");
    let settings = folder.join("CustomChars/CH_UT/UTCustomChar.ini");
    let figures = folder.join("CustomChars/CH_UT.upk");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(&settings, "+Characters=(robot)").unwrap();
    fs::write(&figures, "figures").unwrap();
    // One that is meant to replace the settings of the game.
    let another = folder.join("Config/UTCustomChar.ini");
    fs::create_dir_all(another.parent().unwrap()).unwrap();
    fs::write(&another, "another").unwrap();
    let root = documents.join("My Games/Unreal Tournament 3/UTGame");
    let stock = root.join("Config/UTCustomChar.ini");
    fs::create_dir_all(stock.parent().unwrap()).unwrap();
    fs::write(&stock, "the game's").unwrap();
    let own = Own {
        game: "ut3".into(),
        name: "Robots".into(),
        files: vec![settings.clone(), figures, another],
        packed: false,
        folders: vec![folder],
        sure: false,
    };
    let cancel = Cancel::default();
    let taken = game.mods.bring(&own, &["ut3"], &cancel, &mut |_| ());
    let id = taken.unwrap().id;
    assert_eq!(game.shown(&id).entry.kind, Kind::Model);
    assert_eq!(game.on(&id), []);
    let tree = root.join("Published/CookedPC");
    for laid in [
        "CustomChars/CH_UT/UTCustomChar.ini",
        "CustomChars/CH_UT.upk",
    ] {
        assert!(tree.join(laid).is_file(), "{laid}");
    }
    assert!(settings.is_file(), "the user's own stays");
    let own_settings = || fs::read_to_string(&stock).unwrap();
    assert_eq!(own_settings(), "the game's");
    game.mods.remove(Some(&game.installed), &id).unwrap();
    assert!(!tree.exists());
    assert_eq!(own_settings(), "the game's");
}

#[cfg(target_os = "macos")]
#[test]
fn a_package_for_ut4_is_laid_whole_and_says_its_maps() {
    let (game, documents) = in_wine("ut4");
    let pak = later::tests::pak(&["Content/Maps/DM-New.umap"]);
    let name = "DM-Something-WindowsNoEditor.pak";
    let own = own("ut4", game.dir.path(), &[(name, pak.clone())]);
    let cancel = Cancel::default();
    let taken = game
        .mods
        .bring(&own, &["ut4"], &cancel, &mut |_| ())
        .unwrap();
    game.on(&taken.id);
    let laid = documents
        .join("UnrealTournament/Saved/Paks/DownloadedPaks")
        .join(name);
    assert_eq!(fs::read(&laid).unwrap(), pak);
    let shown = game.shown(&taken.id);
    assert_eq!(shown.maps, ["DM-New"]);
    assert_eq!(shown.entry.kind, Kind::Map);
    game.off(&taken.id);
    assert!(!laid.exists());
}

#[test]
fn a_file_named_by_its_md5_is_held_to_that() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("x.part");
    let load_it = |md5: &str| {
        let wanted = Download {
            md5: Some(md5.to_owned()),
            size: 0,
            addresses: vec!["https://one.example/x".into()],
            ..Download::default()
        };
        let open: Open = &|_| Ok(Box::new(&b"abc"[..]));
        load(&wanted, &to, &Cancel::default(), open, &mut |_| ())
    };
    load_it("900150983cd24fb0d6963f7d28e17f72").unwrap();
    assert!(matches!(
        load_it("900150983cd24fb0d6963f7d28e17f73"),
        Err(ModError::WrongFile)
    ));
}

#[test]
fn a_plugin_goes_beside_the_game_and_leaves_no_trace() {
    let game = Game::with("ut4");
    let files: [(&str, &[u8]); 3] = [
        ("NetcodePlus.uplugin", b"{}"),
        (
            "Binaries/Win64/UE4-NetcodePlus-Win64-Shipping.dll",
            b"program",
        ),
        ("Binaries/Win64/UE4Server-x-Win64-Shipping.dll", b"server"),
    ];
    let bytes = umod::tests::package(&files);
    let file = game.dir.path().join("download");
    fs::write(&file, &bytes).unwrap();
    let mut entry: Entry = serde_json::from_str(ENTRY).unwrap();
    entry.page = plugin::NETCODE_PLUS.into();
    let take = |page: &str, name: &str| {
        let download = download(&bytes, name);
        let entry = Entry {
            page: page.into(),
            ..entry.clone()
        };
        let cancel = Cancel::default();
        game.mods
            .take_in("ut4", &entry, &download, &file, &cancel, &mut |_| ())
            .map(|()| download.sha1)
    };
    // Any other mod with a program in it brings nothing.
    assert!(matches!(take("cc/1", "a"), Err(ModError::Nothing(_))));
    let id = take(plugin::NETCODE_PLUS, "b").unwrap();

    let plugins = game.dir.path().join("UnrealTournament/Plugins");
    fs::create_dir_all(&plugins).unwrap();
    let program = plugins.join("NetcodePlus").join(files[1].0);
    game.on(&id);
    assert_eq!(fs::read(&program).unwrap(), b"program");
    assert!(!program
        .with_file_name("UE4Server-x-Win64-Shipping.dll")
        .exists());
    game.off(&id);
    assert!(plugins.is_dir() && !plugins.join("NetcodePlus").exists());

    // One the user put there stays whole, and nothing is mixed into it.
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    fs::write(&program, "their own").unwrap();
    game.on(&id);
    assert!(!plugins.join("NetcodePlus/NetcodePlus.uplugin").exists());
    game.off(&id);
    assert_eq!(fs::read(&program).unwrap(), b"their own");
}

/// Settings of UT2003 as they matter here, with the folders to look into.
const OF_2003: &str = "[URL]\r\nName=Me\r\nClass=Engine.Pawn\r\nLocalMap=NvidiaLogo.ut2\r\n\
    [Engine.Engine]\r\nConsole=XInterface.ExtendedConsole\r\n\
    [Core.System]\r\nCacheExt=.uxx\r\nPaths=../System/*.u\r\nPaths=../Maps/*.ut2\r\n\
    [WinDrv.WindowsClient]\r\nWindowedViewportX=1920\r\n\
    [Engine.GameEngine]\r\nServerPackages=Core\r\nMainMenuClass=XInterface.UT2MainMenu\r\n";
const OF_FACE_OFF: &str = "[URL]\nName=Player\nClass=Engine.Pawn\nLocalMap=FOLogo.ut2\n\
    [Engine.Engine]\nConsole=XInterface.ExtendedConsole\n\
    [Core.System]\nPaths=../Faceoff/System/*.u\nPaths=../Faceoff/Maps/*.ut2\nPaths=../Maps/*.ut2\n\
    [WinDrv.WindowsClient]\nWindowedViewportX=640\n\
    [Engine.GameEngine]\nServerPackages=Faceoff\nMainMenuClass=Faceoff.FOGUI_MainMenu\n\
    [faceoff.GameFaceoff]\nSpawnProtectionTime=3\n";

fn ut2003() -> Game {
    let mut game = Game::with("ut2003");
    let system = game.installed.place.data_dir.join("System");
    fs::write(system.join("UT2003.ini"), OF_2003).unwrap();
    let user = "[DefaultPlayer]\r\nName=Me\r\n[Engine.Input]\r\nW=MoveForward\r\n";
    fs::write(system.join("User.ini"), user).unwrap();
    let maps = game.installed.place.data_dir.join("Maps");
    fs::write(maps.join("Entry.ut2"), "the game's").unwrap();
    game.installed.place.settings = Some(system.join("UT2003.ini"));
    game
}

const FACE_OFF: [(&str, &str); 6] = [
    ("Faceoff\\Clean\\Default_Faceoff.ini", OF_FACE_OFF),
    ("Faceoff\\Maps\\Entry.ut2", "its own"),
    ("Faceoff\\Maps\\FOLogo.ut2", "logo"),
    ("System\\Faceoff.ini", OF_FACE_OFF),
    ("System\\Faceoff.u", "code"),
    (
        "System\\FaceoffUser.ini",
        "[DefaultPlayer]\nName=Player\nCharacter=T_Model1\n",
    ),
];

fn starts_as_face_off(game: &Game, id: &str) {
    let place = &game.installed.place;
    let start = game.mods.start(id, place).unwrap().unwrap();
    assert_eq!(
        start.arguments,
        ["-ini=Faceoff.ini", "-userini=FaceoffUser.ini"]
    );
    assert!(start.follows);
    // The game is made ready after that, and what it says then counts.
    let mine = OF_2003.replace("1920", "2560");
    fs::write(place.data_dir.join("System/UT2003.ini"), &mine).unwrap();
    game.mods.start(id, place).unwrap();
    let text = game.file("System/Faceoff.ini").unwrap();
    let value = |section, key| crate::screen::value_of(&text, section, key);
    let engine = "Engine.GameEngine";
    assert_eq!(
        value(engine, "MainMenuClass"),
        Some("Faceoff.FOGUI_MainMenu")
    );
    assert_eq!(value("URL", "LocalMap"), Some("FOLogo.ut2"));
    assert_eq!(value("URL", "Name"), Some("Me"));
    let client = "WinDrv.WindowsClient";
    assert_eq!(value(client, "WindowedViewportX"), Some("2560"));
    assert_eq!(
        value("faceoff.GameFaceoff", "SpawnProtectionTime"),
        Some("3")
    );
    let paths: Vec<&str> = text.lines().filter(|l| l.starts_with("Paths=")).collect();
    assert_eq!(
        paths,
        [
            "Paths=../Faceoff/System/*.u",
            "Paths=../Faceoff/Maps/*.ut2",
            "Paths=../System/*.u",
            "Paths=../Maps/*.ut2"
        ]
    );
    let keys = game.file("System/FaceoffUser.ini").unwrap();
    assert!(keys.contains("Character=T_Model1") && keys.contains("W=MoveForward"));
    let map = |name: &str| game.file(name);
    assert_eq!(map("Faceoff/Maps/Entry.ut2").as_deref(), Some("its own"));
    assert_eq!(map("Maps/Entry.ut2").as_deref(), Some("the game's"));
    let shown = game.shown(id);
    assert!(shown.own_start && !shown.broken && shown.kept.is_empty());
    assert!(shown.maps.is_empty());
    fs::write(place.data_dir.join("System/UT2003.ini"), OF_2003).unwrap();
}

#[test]
fn a_mod_of_ut2003_with_its_own_menu_starts_with_it() {
    let game = ut2003();
    let before = game.files();
    let id = game.have("FaceOff", &FACE_OFF);
    game.on(&id);
    starts_as_face_off(&game, &id);
    game.off(&id);
    assert_eq!(game.files(), before);
    assert!(!game.installed.place.data_dir.join("Faceoff").exists());
}

#[test]
fn one_that_was_spread_over_the_game_is_brought_together() {
    let game = ut2003();
    let before = game.files();
    let id = game.have("FaceOff", &FACE_OFF);
    // As the versions before had it.
    let mut library = game.mods.load();
    let owned = &mut library.mods[0];
    owned.start = None;
    let root = game.mods.folder.join(&id);
    fs::rename(root.join("Faceoff/Maps"), root.join("Maps")).unwrap();
    for piece in &mut owned.pieces {
        piece.folder = piece.folder.replace("Faceoff/", "");
    }
    game.mods.save(&library).unwrap();
    game.on(&id);
    assert_eq!(game.shown(&id).kept, ["Entry.ut2"]);
    assert!(game.shown(&id).own_start);
    starts_as_face_off(&game, &id);
    assert!(!root.join("Maps").exists());
    game.off(&id);
    assert_eq!(game.files(), before);
}

#[test]
fn what_a_start_would_miss_is_known_before() {
    let game = ut2003();
    let system = game.installed.place.data_dir.join("System");
    fs::write(system.join("Engine.u"), package::package(&["Core"])).unwrap();
    fs::write(system.join("Core.u"), package::package(&[])).unwrap();
    let code = package::package(&["Core", "Engine", "SkaarjPack"]);
    let map = package::package(&["Engine", "Chaos", "MechStandard", "MyLevel"]);
    let id = game.have_bytes(
        "Chaos",
        &[
            ("System\\Chaos.u", &code),
            ("Maps\\Duel-Arena.ut2", &map),
            ("Maps\\Entry.ut2", &map),
        ],
    );
    let lacks = |map: Option<&str>| {
        let first = map.map(Beginning::on);
        game.mods.lacks(&game.installed, None, first.as_ref())
    };
    assert!(lacks(Some("Duel-Arena")).is_empty(), "it is not on yet");
    assert!(lacks(None).is_empty());
    game.on(&id);
    assert_eq!(game.shown(&id).maps, ["Duel-Arena"]);
    assert_eq!(game.shown(&id).needs, ["MechStandard", "SkaarjPack"]);
    assert_eq!(lacks(Some("Duel-Arena")), ["MechStandard", "SkaarjPack"]);
    assert_eq!(
        game.mods.lacks(&game.installed, Some(&id), None),
        ["SkaarjPack"]
    );
    // In the menu of the game everything in the code can be chosen, but no
    // map is open yet.
    assert_eq!(lacks(None), ["SkaarjPack"]);
    // A map of the game needs nothing of it until its mutator is chosen.
    assert!(lacks(Some("DM-Stock")).is_empty());
    let chosen = "[xInterface.Tab_InstantActionMutators]\r\nLastActiveMutators=Chaos.Mut\r\n";
    fs::write(system.join("UT2003.ini"), format!("{OF_2003}{chosen}")).unwrap();
    assert_eq!(lacks(Some("DM-Stock")), ["SkaarjPack"]);
    // What this match is asked to be counts, not how the last one was.
    let with = |mutators| Beginning {
        rules: Some(quick::Rules {
            mutators,
            ..quick::Rules::default()
        }),
        ..Beginning::on("DM-Stock")
    };
    let asked = |mutators| {
        let first = with(mutators);
        game.mods.lacks(&game.installed, None, Some(&first))
    };
    assert!(asked(false).is_empty());
    let kept = game.mods.data_dir.join("quick-start.json");
    fs::write(&kept, r#"{"ut2003": {"without_mutators": true}}"#).unwrap();
    assert!(lacks(Some("DM-Stock")).is_empty());
    assert_eq!(asked(true), ["SkaarjPack"]);
    fs::remove_file(kept).unwrap();
    let pack = package::package(&["Engine"]);
    let more = game.have_bytes(
        "Bonus Pack",
        &[
            ("System\\SkaarjPack.u", &pack),
            ("StaticMeshes\\MechStandard.usx", &pack),
        ],
    );
    game.on(&more);
    assert!(lacks(Some("Duel-Arena")).is_empty());
    assert!(lacks(Some("DM-Stock")).is_empty());
    assert!(lacks(None).is_empty());
}

#[test]
fn a_mutator_that_lacks_something_is_left_out_of_a_start_in_the_menu() {
    let game = ut2003();
    let system = game.installed.place.data_dir.join("System");
    fs::write(system.join("Engine.u"), package::package(&[])).unwrap();
    let broken = package::package(&["Engine", "SkaarjPack"]);
    let sound = package::package(&["Engine"]);
    let id = game.have_bytes(
        "Two",
        &[("System\\Chaos.u", &broken), ("System\\Sound.u", &sound)],
    );
    game.on(&id);
    let with = |list: &str| {
        let section = "[xInterface.Tab_InstantActionMutators]\r\nLastActiveMutators=";
        format!("{OF_2003}{section}{list}\r\n")
    };
    let settings = system.join("UT2003.ini");
    let data_dir = &game.mods.data_dir;
    let text = || fs::read_to_string(&settings).unwrap();
    let all = "XGame.MutInstaGib,Chaos.MutChaos,Sound.Loud";

    fs::write(&settings, with(all)).unwrap();
    let left_out = || game.mods.set_broken_aside(&game.installed).unwrap();
    assert_eq!(left_out(), ["Chaos"]);
    assert_eq!(text(), with("XGame.MutInstaGib,Sound.Loud"));
    quick::put_back(data_dir, "ut2003").unwrap();
    assert_eq!(text(), with(all));
    assert!(!data_dir.join("mutators-aside.json").exists());

    // What was chosen in the game meanwhile stays.
    assert_eq!(left_out(), ["Chaos"]);
    fs::write(&settings, with("Sound.Loud")).unwrap();
    quick::put_back(data_dir, "ut2003").unwrap();
    assert_eq!(text(), with("Sound.Loud"));

    // The only one: the game may write an empty list, or none at all.
    fs::write(&settings, with("Chaos.MutChaos")).unwrap();
    assert_eq!(left_out(), ["Chaos"]);
    assert_eq!(text(), with(""));
    fs::write(&settings, OF_2003).unwrap();
    quick::put_back(data_dir, "ut2003").unwrap();
    let list = "xInterface.Tab_InstantActionMutators";
    let now = text();
    let now = crate::screen::value_of(&now, list, "LastActiveMutators");
    assert_eq!(now, Some("Chaos.MutChaos"));

    // One that is whole itself and loads the broken one by its name: that
    // counts within one mod.
    let naming = |name: &[u8]| [sound.as_slice(), b"\x19Class'", name, b".Bow'\0"].concat();
    let (parts, chaos) = (naming(b"Parts"), naming(b"Chaos"));
    let files: [(&str, &[u8]); 3] = [
        ("System\\Fun.u", &parts),
        ("System\\Parts.u", &broken),
        ("System\\Other.u", &chaos),
    ];
    let more = game.have_bytes("Three", &files);
    game.on(&more);
    fs::write(&settings, with("Fun.MutFun,Other.MutOther")).unwrap();
    let first = Beginning::on("DM-Stock");
    let lacks = game.mods.lacks(&game.installed, None, Some(&first));
    assert_eq!(lacks, ["SkaarjPack"]);
    assert_eq!(left_out(), ["Fun"]);
    assert_eq!(text(), with("Other.MutOther"));
    quick::put_back(data_dir, "ut2003").unwrap();

    // Nothing is touched once it is complete.
    fs::write(&settings, with(all)).unwrap();
    let more = game.have_bytes("Pack", &[("System\\SkaarjPack.u", &sound)]);
    game.on(&more);
    assert!(left_out().is_empty());
    assert_eq!(quick::put_back(data_dir, "ut2003").ok(), Some(()));
}

#[cfg(target_os = "macos")]
#[test]
fn what_a_mod_for_ut3_lacks_is_said() {
    let (game, _documents) = in_wine("ut3");
    let map = newer::tests::package(&["Core", "BombingRun", "New_Art"], true);
    let art = newer::tests::package(&["Core", "TH_Skies"], false);
    let code = newer::tests::package(&["Core", "Vehicles"], true);
    let core = game.installed.place.install_dir.join("UTGame/CookedPC");
    fs::write(core.join("Core.u"), "core").unwrap();
    let files = [
        ("DM-New.ut3", map),
        ("New_Art.upk", art),
        ("NewMut.u", code),
    ];
    let own = own("ut3", game.dir.path(), &files);
    let cancel = Cancel::default();
    let taken = game
        .mods
        .bring(&own, &["ut3"], &cancel, &mut |_| ())
        .unwrap();
    game.on(&taken.id);
    let mut needs = game.shown(&taken.id).needs;
    needs.sort();
    assert_eq!(needs, ["BombingRun", "TH_Skies", "Vehicles"]);
    let on = Beginning::on("DM-New");
    let lacks = |first| game.mods.lacks(&game.installed, None, first);
    // The map, what it needs in turn and the code that came with it; in the
    // menu the code alone.
    assert_eq!(lacks(Some(&on)), ["BombingRun", "TH_Skies", "Vehicles"]);
    assert_eq!(lacks(None), ["Vehicles"]);
    assert!(lacks(Some(&Beginning::on("DM-Deck"))).is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn what_a_mod_for_ut4_lacks_is_said() {
    let (game, _documents) = in_wine("ut4");
    let paks = &game.installed.place.install_dir;
    let paks = paks.join("UnrealTournament/Content/Paks");
    fs::create_dir_all(&paks).unwrap();
    let theirs = newer::tests::pak(&[("Content/Own/Cube.uasset", &[])]);
    fs::write(paks.join("UnrealTournament-WindowsNoEditor.pak"), theirs).unwrap();
    let needs = ["/Script/Engine", "/Game/Own/Cube", "/Game/Pack/Wall"];
    let map = newer::tests::pak(&[("Content/Maps/DM-New.umap", &needs)]);
    let cancel = Cancel::default();
    let bring = |name: &str, pak: Vec<u8>| {
        let own = own("ut4", game.dir.path(), &[(name, pak)]);
        let mods = &game.mods;
        let taken = mods.bring(&own, &["ut4"], &cancel, &mut |_| ()).unwrap();
        game.on(&taken.id);
        taken.id
    };
    let id = bring("DM-New-WindowsNoEditor.pak", map);
    assert_eq!(game.shown(&id).needs, ["/Game/Pack/Wall"]);
    let lacks = |first| game.mods.lacks(&game.installed, None, first);
    let on = Beginning::on("DM-New");
    assert_eq!(lacks(Some(&on)), ["/Game/Pack/Wall"]);
    assert_eq!(lacks(None), ["/Game/Pack/Wall"]);
    let pack = newer::tests::pak(&[("Content/Pack/Wall.uasset", &[])]);
    bring("Pack-WindowsNoEditor.pak", pack);
    assert!(game.shown(&id).needs.is_empty());
    assert!(lacks(Some(&on)).is_empty());
}

#[test]
fn the_maps_of_a_game_are_found_beside_its_program_too() {
    // As on Linux: the game in one folder, what is the user's in another.
    let bench = Game::new();
    let mut installed = bench.installed.clone();
    let program = bench.dir.path().join("game");
    for (root, file) in [
        (&program, "Maps/DM-Deck16][.unr"),
        (&program, "Maps/CTF-Face.unr"),
        (&program, "System/MonsterHunt.u"),
        (&installed.place.data_dir, "Maps/DM-Mine.unr"),
        (&installed.place.data_dir, "Maps/MH-Mine.unr"),
    ] {
        let file = root.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "").unwrap();
    }
    installed.place.install_dir = program;
    let found = bench.mods.quick_start(&installed).unwrap();
    let maps = |id: &str| found.modes.iter().find(|mode| mode.id == id).unwrap();
    assert_eq!(maps("dm").maps, ["DM-Deck16][", "DM-Mine", "DM-Stock"]);
    assert_eq!(maps("ctf").maps, ["CTF-Face"]);
    assert_eq!(maps("mh").maps, ["MH-Mine"]);
}
