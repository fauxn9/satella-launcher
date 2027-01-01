//! Where the fixes stand in the game's code: this one build's places (game 1.0.2.1), each with the length and the hash of the code that is
//! there. None of the game's bytes are here ([`Code`]). From Mandy's `shiraz-game` (`hooks.rs`, `mips.rs`, GPL-3.0-or-later).

use super::code::Code;

/// A direct call (`call rel32`) in title code: where it is and what it calls.
#[derive(Debug, Clone, Copy)]
pub struct CallSite {
    pub rva: usize,
    pub target: usize,
}

impl CallSite {
    /// Its five bytes: a call that names its target from where it stands.
    pub const fn bytes(&self) -> [u8; 5] {
        call_bytes(self.rva, self.target)
    }

    /// The five bytes of a jump there in place of the call.
    pub const fn jump_bytes(&self) -> [u8; 5] {
        let [_, a, b, c, d] = self.bytes();
        [0xE9, a, b, c, d]
    }
}

/// A direct call at `site` of `target`.
const fn call_bytes(site: usize, target: usize) -> [u8; 5] {
    let [a, b, c, d] = ((target as i64 - (site as i64 + 5)) as i32).to_le_bytes();
    [0xE8, a, b, c, d]
}

/// A title function to detour.
#[derive(Debug, Clone, Copy)]
pub struct Function {
    /// Its offset in the image.
    pub rva: usize,
    /// Its first whole instructions, five bytes or more: what the detour's
    /// jump displaces. None is a relative branch or a branch's target.
    pub entry: Code,
    /// Offsets in `entry` of the 32-bit displacements of RIP-relative
    /// operands.
    pub rip_relative: &'static [usize],
}

impl Function {
    /// Whether the code at its place in the image mapped at `base` is the one expected.
    ///
    /// # Safety
    /// The image is mapped at `base` and the function lies inside it.
    pub unsafe fn stands(&self, base: usize) -> bool {
        // SAFETY: this function's contract.
        unsafe { self.entry.read(base + self.rva) }.is_some()
    }
}

/// One of the title's two unsubscribes (`late_unsubscribe.rs`): `(registry, entry)`, no result. A
/// registry of subscribers has two lists, each with a lock word and two arrays of records that name an entry by its
/// key; each list has an unsubscribe of its own, which takes the entry out of the list and its key out of the arrays.
#[derive(Debug, Clone, Copy)]
pub struct Unsubscribe {
    /// The function; the entry is what a replacement writes over.
    pub function: Function,
    /// The whole of it.
    pub whole: Code,
    /// Offsets in the registry: the list's lock word (1 while taken) and its first entry.
    pub lock_at: usize,
    pub first_at: usize,
    /// The first array's count and its records (48 bytes each, the key at `KEY_AT`): one of the entry's is taken out,
    /// the last put in its place.
    pub records_count_at: usize,
    pub records_at: usize,
    /// The second array's: one of the entry's stays, its key made -1.
    pub marked_count_at: usize,
    pub marked_at: usize,
    pub marked_size: usize,
    pub marked_key_at: usize,
}

impl Unsubscribe {
    pub const RECORD: usize = 0x30;
    pub const KEY_AT: usize = 0x24;
}

/// One of the title's two small pools of slots (`slot_pools.rs`): a 64-bit word with a bit for each free
/// slot, and the slots.
#[derive(Debug, Clone, Copy)]
pub struct SlotPool {
    /// Takes the lowest free slot: no arguments, its address. The entry is what a replacement writes over.
    pub take: Function,
    /// The whole of it.
    pub whole: Code,
    /// Gives a slot back: its address. As above.
    pub give: Function,
    pub give_whole: Code,
    /// Offsets in the image: the word, and the first slot.
    pub free: usize,
    pub slots: usize,
    pub stride: usize,
    pub count: u32,
}

/// A search in the title's table of what a frame draws that has no end where there is nothing to find (the module of its name,
/// `list_search.rs`). Every other search of the table ends at a group with a place never used.
#[derive(Debug, Clone, Copy)]
pub struct ListSearch {
    /// The function, whole but for its first three instructions, where another hook may stand.
    pub whole: Function,
    /// The jump with which it goes on to the next group (`eax`, counted up right before), and the look it goes back to.
    pub next: usize,
    pub look: usize,
    /// Its own way out, with nothing done.
    pub leave: usize,
}

impl ListSearch {
    /// The jump's five bytes.
    pub const fn jump(&self) -> [u8; 5] {
        CallSite { rva: self.next, target: self.look }.jump_bytes()
    }
}

/// How the title makes an entry of the pool a clearing of the world walks (`late_mark.rs`): it marks the
/// place as taken before the entry is made.
#[derive(Debug, Clone, Copy)]
pub struct LateMark {
    /// The function, whole.
    pub whole: Function,
    /// The mark: two loads from the pool and the `or` into the place's word. (Not a function: what a patch takes out.)
    pub mark: Function,
    /// The last step: `(at, number)`, a store.
    pub last: CallSite,
    /// The offset in the image of the pool's address.
    pub pool: usize,
}

/// Two steps of the title's graph of a frame's simulation that do not wait for each other: one places people in the world, one clears it
/// (`world_clear.rs`). (Only `asks` is changed; the rest is compared.)
#[derive(Debug, Clone, Copy)]
pub struct WorldClear {
    /// Where the function that makes the graph puts the placing's step in its frame, and the call behind it.
    pub placing: Function,
    /// How far up its frame that is.
    pub kept: u32,
    /// The making of the clearing's step, up to the load behind [`Self::asks`].
    pub clearing: Function,
    /// The call that asks for the step just made: of `current`.
    pub asks: CallSite,
    /// `(step, 1)`: the step on top of the stack waits for this one too.
    pub waits_for: Function,
    /// `() -> step`: the one on top of the stack.
    pub current: Function,
}

/// The pool of what the title's streaming knows of each texture, made once, of a fixed count (the module of its name,
/// `texture_room.rs`). The title stops itself where a take finds it empty (`+0x3E425DA`).
#[derive(Debug, Clone, Copy)]
pub struct TexturePool {
    /// The one call of what makes it: `(pool, count, bytes of a record)`.
    pub made: CallSite,
    /// The records the title asks for, and the most there can be: an index is 16 bits, the highest few are marks, and the
    /// table made after it from the same count is `table_more` longer.
    #[allow(dead_code, reason = "what the tests hold the count against")]
    pub stock: u32,
    pub most: u32,
    #[allow(dead_code, reason = "as above")]
    pub table_more: u32,
}

/// A global of the title that holds a pointer, and an instruction that loads it: a `mov` of seven bytes, the distance to the
/// global from its fourth on. It is compared before the global is read.
#[derive(Debug, Clone, Copy)]
pub struct Loaded {
    pub at: usize,
    pub by: usize,
}

impl Loaded {
    /// Where the distance is in the image, and what it is.
    pub const fn distance(&self) -> (usize, [u8; 4]) {
        (self.by + 3, (self.at.wrapping_sub(self.by + 7) as u32).to_le_bytes())
    }
}

/// A callback of the title's frame reset that makes a pass's states again from the pass's render target and its effect, and
/// reads through both without a look (`reset_pass.rs`).
#[derive(Debug, Clone, Copy)]
pub struct ResetPass {
    /// Takes nothing; nobody uses what it returns.
    pub pass: Function,
    /// The pointers to the target and to the effect.
    pub target: Loaded,
    pub effect: Loaded,
}

/// Two questions of the title as what was fixed to an object that broke goes over to its other half (the module of its name,
/// `broken_halves.rs`).
#[derive(Debug, Clone, Copy)]
pub struct BrokenHalves {
    /// `(skeleton, number, out) -> record` of the first half: the bone a thing is fixed to. The one call of it.
    pub bone: CallSite,
    /// The function, whole.
    pub bone_code: Function,
    /// `(skeleton, out, name)` of the other half: the bone of that name.
    pub named: CallSite,
    pub named_code: Function,
}

/// A hit nobody survives, and the part of an object it needs without a look at whether it is there (the module of its name,
/// `missing_part.rs`).
#[derive(Debug, Clone, Copy)]
pub struct MissingPart {
    /// `(object, flag, hit)`, no result.
    pub hit: Function,
    /// `(what was kept for it)`, no result: work put off, which looks for the part itself and then calls `hit`.
    pub put_off: Function,
    /// `(number) -> part`, or null; whole.
    pub part: Function,
    /// Asks for a part to be made: `(maker, object, kind, part, 1, 1, 1, 1, 5)`, no result.
    pub ask: Function,
    /// The pointer to the maker, as `hit` loads it.
    pub maker: Loaded,
}

/// The collection of the scripts' objects as a session ends (`script_end.rs`), between the scripts' end
/// and that of the pools the objects are in.
#[derive(Debug, Clone, Copy)]
pub struct ScriptEnd {
    /// The calls around it, one after the other.
    pub around: Function,
    /// The one call of it there.
    pub once: CallSite,
    /// The collection, whole: no arguments, `al` whether any object had something to do at its end.
    pub collect: Function,
}

/// The further points a vehicle's distances to the cameras are worked out from: a list on the heap that one function
/// adds to every frame, and that another copies now and then into 256 floats on its stack (the module of its name,
/// `detail_points.rs`).
#[derive(Debug, Clone, Copy)]
pub struct DetailPoints {
    /// The function that copies them and empties the list, whole. (Only compared.)
    pub reader: Function,
    /// What adds a point: from the load of `rdx` ahead of [`Self::room`] to the jump behind it. (Not a function.)
    pub around: Function,
    /// In there, `mov eax, [rbp + COUNT]` and `cmp eax, [rbp + ROOM]`: the list's owner in `rbp`.
    pub room: Function,
}

impl DetailPoints {
    /// In the owner: how many the list has room for, how many it has, and where they are.
    pub const ROOM: usize = 0x4C8;
    pub const COUNT: usize = 0x4CC;
    pub const POINTS: usize = 0x4D0;
}

/// The two of the build in [`hooks`] (a constant: a replacement has no other way to know which list it stands for).
pub const UNSUBSCRIBES: [Unsubscribe; 2] = [
    Unsubscribe {
        // push rax; mov r8d, 1.
        function: Function { rva: 0x507_F850, entry: Code::new(7, 0x11e2_044a_70a9_8827), rip_relative: &[] },
        whole: Code::new(0x131, 0x83fc_01b3_d105_a9a5),
        lock_at: 0x4C,
        first_at: 0x40,
        records_count_at: 0x24,
        records_at: 0x28,
        marked_count_at: 0x34,
        marked_at: 0x38,
        marked_size: 0x28,
        marked_key_at: 0x24,
    },
    Unsubscribe {
        function: Function { rva: 0x540_25C0, entry: Code::new(7, 0x11e2_044a_70a9_8827), rip_relative: &[] },
        whole: Code::new(0x135, 0xc582_2182_1305_bc73),
        lock_at: 0x7C,
        first_at: 0x70,
        records_count_at: 0x54,
        records_at: 0x58,
        marked_count_at: 0x64,
        marked_at: 0x68,
        marked_size: 0x50,
        marked_key_at: 0x48,
    },
];

/// The two of the build in [`hooks`] (a constant: a replacement has no other way to know which pool it stands for): the
/// events the batches of jobs are waited for with, and locks. The title's set-up frees 40 and 16 of them.
pub const SLOT_POOLS: [SlotPool; 2] = [
    SlotPool {
        // mov rax, [rip + ...].
        take: Function { rva: 0x55D_43A0, entry: Code::new(7, 0x07c2_6fc7_512e_9dea), rip_relative: &[3] },
        whole: Code::new(48, 0xef36_c9a9_4fd7_0874),
        // lea rax, [rip + ...].
        give: Function { rva: 0x503_0CD0, entry: Code::new(7, 0x2cda_9ea7_3ca8_76bd), rip_relative: &[3] },
        give_whole: Code::new(31, 0x1d0f_8259_0675_a75f),
        free: 0x9FE_5F00,
        slots: 0x9FE_5BC0,
        stride: 8,
        count: 40,
    },
    SlotPool {
        take: Function { rva: 0xAD_5DB0, entry: Code::new(7, 0xd0c4_8284_7f5b_b83f), rip_relative: &[3] },
        whole: Code::new(55, 0xccfd_5ed6_4f72_9824),
        give: Function { rva: 0x44_8320, entry: Code::new(7, 0xc71b_ca11_bfc1_6d76), rip_relative: &[3] },
        give_whole: Code::new(37, 0x72f6_2cac_8b61_b570),
        free: 0x9FE_5F08,
        slots: 0x9FE_5D00,
        stride: 0x20,
        count: 16,
    },
];

/// All of them, for one build.
#[derive(Debug, Clone, Copy)]
pub struct Hooks {
    pub unsubscribes: Option<[Unsubscribe; 2]>,
    pub slot_pools: Option<[SlotPool; 2]>,
    pub list_search: Option<ListSearch>,
    pub late_mark: Option<LateMark>,
    pub world_clear: Option<WorldClear>,
    pub texture_pool: Option<TexturePool>,
    pub reset_pass: Option<ResetPass>,
    pub broken_halves: Option<BrokenHalves>,
    pub missing_part: Option<MissingPart>,
    pub script_end: Option<ScriptEnd>,
    pub detail_points: Option<DetailPoints>,
}

const HOOKS: Hooks = Hooks {
    unsubscribes: Some(UNSUBSCRIBES),
    slot_pools: Some(SLOT_POOLS),
    list_search: Some(ListSearch {
        whole: Function { rva: 0x50E_B756, entry: Code::new(875, 0x5fec_66f2_0518_55eb), rip_relative: &[] },
        next: 0x50E_B9D3,
        look: 0x50E_B80F,
        leave: 0x50E_B910,
    }),
    late_mark: Some(LateMark {
        whole: Function { rva: 0xE5_0F40, entry: Code::new(272, 0x55f6_aaf3_37e2_fb0c), rip_relative: &[] },
        mark: Function { rva: 0xE5_0F92, entry: Code::new(11, 0xecac_06d4_b997_eadf), rip_relative: &[] },
        last: CallSite { rva: 0xE5_1040, target: 0x4EA_3F00 },
        pool: 0xA04_EC10,
    }),
    world_clear: Some(WorldClear {
        placing: Function { rva: 0x2E1_DB5F, entry: Code::new(10, 0x20c4_c967_7540_d595), rip_relative: &[] },
        kept: 0x50,
        clearing: Function { rva: 0x2E1_DCFB, entry: Code::new(69, 0x6369_89af_8d60_ba6a), rip_relative: &[] },
        asks: CallSite { rva: 0x2E1_DD38, target: 0x12E_C1F0 },
        waits_for: Function { rva: 0x190_2FD0, entry: Code::new(16, 0xe5bc_0d28_c2ff_5132), rip_relative: &[] },
        current: Function { rva: 0x12E_C1F0, entry: Code::new(16, 0x689c_b5fb_2b8c_34b9), rip_relative: &[] },
    }),
    texture_pool: Some(TexturePool {
        made: CallSite { rva: 0x5DC_1061, target: 0x5B5_5A90 },
        stock: 40_000,
        most: 60_000,
        table_more: 4_096,
    }),
    reset_pass: Some(ResetPass {
        // push r14, rsi, rdi, rbp.
        pass: Function { rva: 0x577_D3C0, entry: Code::new(5, 0x46f5_a0ae_9142_b9a8), rip_relative: &[] },
        target: Loaded { at: 0x7B9_7610, by: 0x577_D590 },
        effect: Loaded { at: 0x861_5FE8, by: 0x577_D44D },
    }),
    broken_halves: Some(BrokenHalves {
        bone: CallSite { rva: 0x131_A8FA, target: 0x4DA_1090 },
        bone_code: Function { rva: 0x4DA_1090, entry: Code::new(81, 0xee8f_c7b7_89ac_dbc1), rip_relative: &[] },
        named: CallSite { rva: 0x131_A940, target: 0x6_E840 },
        named_code: Function { rva: 0x6_E840, entry: Code::new(52, 0xb33b_ace0_9aa2_bb8f), rip_relative: &[] },
    }),
    missing_part: Some(MissingPart {
        // push r15; push r14; push r12.
        hit: Function { rva: 0x2B8_31E0, entry: Code::new(6, 0xfe94_e844_7ef0_8eb7), rip_relative: &[] },
        // push r15; push r14; push rsi.
        put_off: Function { rva: 0x3BB_31A0, entry: Code::new(5, 0x32e7_a4b4_3d7f_319c), rip_relative: &[] },
        part: Function { rva: 0x504_9640, entry: Code::new(101, 0x7095_d7ef_7fa0_c13e), rip_relative: &[] },
        ask: Function { rva: 0x52_A0C0, entry: Code::new(19, 0x6b6b_f828_8b85_4d55), rip_relative: &[] },
        maker: Loaded { at: 0xAB5_6E30, by: 0x2B8_364F },
    }),
    script_end: Some(ScriptEnd {
        around: Function { rva: 0x29D_FB5A, entry: Code::new(36, 0x6640_fa8f_53d3_b460), rip_relative: &[] },
        once: CallSite { rva: 0x29D_FB69, target: 0x404_6C20 },
        collect: Function { rva: 0x404_6C20, entry: Code::new(31, 0x4a2b_6165_6a37_3ebe), rip_relative: &[] },
    }),
    detail_points: Some(DetailPoints {
        reader: Function { rva: 0x3D4_3BD0, entry: Code::new(4261, 0xa90d_e379_ac70_d7ca), rip_relative: &[] },
        around: Function { rva: 0x314_BC8F, entry: Code::new(23, 0x8dbe_9061_c726_3d43), rip_relative: &[] },
        room: Function { rva: 0x314_BC94, entry: Code::new(12, 0xf3c7_6adc_5100_a4d1), rip_relative: &[] },
    }),
};

/// The places of the build whose program has this BLAKE3, if it is the one known.
pub fn hooks(blake3_hex: &str) -> Option<&'static Hooks> {
    (blake3_hex == super::BUILD).then_some(&HOOKS)
}
