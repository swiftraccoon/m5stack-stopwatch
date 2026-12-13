//! Wing poses and field mushrooms. Compile the layers once so a flutter
//! only selects a frame. Transparent pixels leave the scenery untouched.

use crate::friends::FRIENDS;
use familiar_render::{Framebuffer, Rgb565};

pub(super) type Sprite = [[u16; 19]; 17];
type Layer = (usize, &'static [&'static [u8]]);

const EMPTY: Layer = (0, &[]);

pub(super) fn draw(
    fb: &mut Framebuffer<'_>,
    id: usize,
    center: (usize, usize),
    ms: u64,
    scale: usize,
    left: bool,
) {
    let friend = &FRIENDS[id];
    let pose = [0, 1, 2, 1][(ms / friend.beat_ms % 4) as usize];
    stamp(fb, &friend.poses[pose], center, scale, left);
}

pub(super) fn mushroom(fb: &mut Framebuffer<'_>, center: (usize, usize)) {
    stamp(fb, &MUSHROOM, center, 1, false);
}

fn stamp<const W: usize, const H: usize>(
    fb: &mut Framebuffer<'_>,
    image: &[[u16; W]; H],
    center: (usize, usize),
    scale: usize,
    left: bool,
) {
    let step = scale as i32;
    let x0 = center.0 as i32 - step / 2;
    let y0 = center.1 as i32 - step / 2;
    let stride = if left { -step } else { step };
    for (dy, row) in image.iter().enumerate() {
        let y = y0 + (dy as i32 - (H / 2) as i32) * step;
        for (dx, &color) in row.iter().enumerate() {
            if color != 0 {
                let x = x0 + (dx as i32 - (W / 2) as i32) * stride;
                for v in 0..step {
                    for u in 0..step {
                        fb.set((x + u) as usize, (y + v) as usize, Rgb565(color));
                    }
                }
            }
        }
    }
}

const fn animate(back: Layer, wings: [Layer; 3], front: Layer) -> [Sprite; 3] {
    let mut frames = [[[0; 19]; 17]; 3];
    let mut i = 0;
    while i < frames.len() {
        paint(&mut frames[i], back);
        paint(&mut frames[i], wings[i]);
        paint(&mut frames[i], front);
        i += 1;
    }
    frames
}

const fn paint<const H: usize, const W: usize>(image: &mut [[u16; W]; H], (top, rows): Layer) {
    let mut y = 0;
    while y < rows.len() {
        let mut x = 0;
        while x < rows[y].len() {
            if rows[y][x] != b' ' {
                image[top + y][x] = color(rows[y][x]);
            }
            x += 1;
        }
        y += 1;
    }
}

const fn color(c: u8) -> u16 {
    match c {
        b'#' => 0x1065,
        b'i' => 0x3107,
        b'v' => 0x6234,
        b'p' => 0xbc5f,
        b'd' => 0xe67f,
        b'P' => 0x927d,
        b'r' => 0xfa2c,
        b'c' => 0xfc32,
        b'm' => 0xd9b1,
        b'f' => 0xfc19,
        b'l' => 0xfe9d,
        b'o' => 0xfc44,
        b'y' => 0xfe87,
        b'h' => 0xff91,
        b't' => 0xc304,
        b'k' => 0xff35,
        b'w' => 0xffbc,
        b'*' => 0xffff,
        b'b' => 0x341b,
        b'a' => 0x5e7f,
        b'B' => 0x2233,
        b'u' => 0xc7bf,
        b'T' => 0x5fdc,
        b'g' => 0x4630,
        b'e' => 0x13ac,
        b'n' => 0xbfeb,
        b'j' => 0xfff5,
        b'G' => 0x67d3,
        b'R' => 0xe985,
        b'S' => 0xa906,
        b'F' => 0xfb8b,
        b'A' => 0xfd8e,
        b'L' => 0xe50c,
        b'Q' => 0x71a9,
        b'H' => 0x398d,
        _ => panic!("unmapped paint color"),
    }
}

pub(super) static BEE: [Sprite; 3] = animate(
    EMPTY,
    [
        (
            0,
            &[
                b"   ####  ###",
                b"  #***u##*ua#",
                b"  #*uuua#uaa#",
                b"   #uuaa#aa#",
                b"    #uaa#a#",
                b"     #aa##",
            ],
        ),
        (
            2,
            &[
                b"  #####  ###",
                b" #***uu##*ua#",
                b" #uuuuua#ua#",
                b"  #uaaaaaa#",
                b"   #######",
            ],
        ),
        (
            4,
            &[
                b"   #####  ##",
                b"  #**uuu##*a#",
                b" #*uuuaaaaa#",
                b"  #uaaaaa#",
                b"   ######",
            ],
        ),
    ],
    (
        2,
        &[
            b"             y   y",
            b"             i  i",
            b"             i i",
            b"      ##########",
            b"    ##hiiiyhhhhyy#",
            b"   #yhiHiyyyyyyyyy#",
            b"  #yhiHiyyy*#yy*#y#",
            b" #iyyiHiyyy##yy##y#",
            b"##iyyiHiyyy##yy##y#",
            b" #iyyiHiyccyyyyycc#",
            b" #iooiiioyyy#yy#yo#",
            b"  #iooiiooyyy##yo#",
            b"   ##oiiiioooooo#",
            b"     ##i#####i##",
            b"       #    #",
        ],
    ),
);

pub(super) static BUTTERFLY: [Sprite; 3] = animate(
    EMPTY,
    [
        (
            0,
            &[
                b"  ####       ####",
                b" #l**l#     #l**l#",
                b"#fllfff#   #fffllf#",
                b"#mffyyff# #ffyyffm#",
                b"#mfyhyff# #ffyhyfm#",
                b"#mffffmm# #mmffffm#",
                b" #mfmmvv# #vvmmfm#",
                b"  #mvpff###ffpvm#",
                b"   ##vffpvvpff##",
                b"  #pffvpvvvpvffp#",
                b" #mfllffvvvffllfm#",
                b" #mffyfvv#vvfyffm#",
                b" #mffffv# #vffffm#",
                b"  #mfpv#   #vpfm#",
                b"   ####     ####",
            ],
        ),
        (
            1,
            &[
                b"    ###      ###",
                b"   #l*l#    #l*l#",
                b"  #flfff#  #ffflf#",
                b"  #mfyhf#  #fhyfm#",
                b"  #mffyf#  #fyffm#",
                b"   #mfmm#  #mmfm#",
                b"    #mvp####pvm#",
                b"     #fpvvvvpf#",
                b"    #fffv##vfff#",
                b"   #mllfv##vfllm#",
                b"   #mfyfv##vfyfm#",
                b"   #mffv#  #vffm#",
                b"    #mv#    #vm#",
                b"     ##      ##",
            ],
        ),
        (
            2,
            &[
                b"     ###    ###",
                b"    #flf#  #flf#",
                b"    #fff#  #fff#",
                b"    #myf#  #fym#",
                b"     #mf#  #fm#",
                b"     #pv####vp#",
                b"      #v####v#",
                b"     #ffv##vff#",
                b"     #yfv##vfy#",
                b"     #mf#  #fm#",
                b"      #v#  #v#",
                b"       #    #",
            ],
        ),
    ],
    (
        1,
        &[
            b"       f    f",
            b"        i  i",
            b"         ##",
            b"       ######",
            b"      #llwwll#",
            b"      #ll#ll#l#",
            b"      #ll#ll#l#",
            b"      #lccllcc#",
            b"       #flllff#",
            b"        ##ff##",
            b"        #lff#",
            b"        #fmm#",
            b"         #fm#",
            b"         #m#",
            b"          #",
        ],
    ),
);

pub(super) static BIRD: [Sprite; 3] = animate(
    (
        0,
        &[
            b"          ##",
            b"         #ua# ##",
            b"        #uaa##a#",
            b"       ##uaaaa#",
            b"      #auuuaaaa#",
            b"     #auuaaaaaaa#",
            b"    #uaaaaawwwwwa#",
            b"##  #uaaaawwww*#a#",
            b"#a###baaawwwww##a##",
            b"#baa#baawwwwww##oy#",
            b" #bbbbaawwwccwwwoo#",
            b"  #bbbaawwwwwwwkk#",
            b" #aabbbawwwwwwwk#",
            b"  ###bbawwkkwkk#",
            b"     ##bbbbkk##",
            b"       #oo#oo#",
            b"        ## ##",
        ],
    ),
    [
        (
            1,
            &[
                b"   ###",
                b"  #uaa#",
                b"  #aaab#",
                b"   #aaab#",
                b"   #abaabb#",
                b"    #aaaabb#",
                b"    #abaabb#",
                b"     #bbbB#",
                b"      ###",
            ],
        ),
        (
            6,
            &[
                b"   ######",
                b"  #uaaaaab#",
                b"  #aabaabbb#",
                b"   #aababbb#",
                b"    #bbbbB#",
                b"     ####",
            ],
        ),
        (
            8,
            &[
                b"     ####",
                b"    #uaaab#",
                b"    #aaaaab#",
                b"    #abbabb#",
                b"    #ababb#",
                b"    #bab#",
                b"     ###",
            ],
        ),
    ],
    EMPTY,
);

pub(super) static FIREFLY: [Sprite; 3] = animate(
    EMPTY,
    [
        (
            0,
            &[
                b"    ###   ##",
                b"   #*uu# #*T#",
                b"   #uTTT#TuT#",
                b"   #uTTT#Tg#",
                b"    #TTg#g#",
                b" n   #ggg#",
                b"nnn   ###",
                b" n",
                b"",
            ],
        ),
        (
            2,
            &[
                b"    ###    ##",
                b"   #*uu####*T#",
                b"   #uTTTuTTT#",
                b"    #uTTTTg#",
                b" n   ####",
            ],
        ),
        (
            4,
            &[
                b"   #####  ###",
                b"  #*uuuu##*T#",
                b"  #uTTTTTTT#",
                b"   ########",
                b"n",
            ],
        ),
    ],
    (
        2,
        &[
            b"             n    n",
            b"             #   #",
            b"              # #",
            b"        ########",
            b"     ###egGTTTTGg#",
            b"   ##jjjn#GTGGGGGg#",
            b"  #jj*jjjn#GGG*#Gg#",
            b" #jj***jjnegGG##Gg#",
            b" #jjj*jjjneegg##Gg#",
            b" #njjjjjneegeGccgg#",
            b" #gnnnnne#eeGGGGg#",
            b"  #gggge# e######",
            b"   ##### ##  ##",
        ],
    ),
);

pub(super) static BAT: [Sprite; 3] = animate(
    EMPTY,
    [
        (
            1,
            &[
                b"   ##         ##",
                b"  #dv#       #vd#",
                b" #ppv#       #vpp#",
                b"#pPPv##     ##vPPp#",
                b"#pPPvv#######vvPPp#",
                b"#pPvPPvvvvvvvPPvPp#",
                b"#vPvPPPvvvvvPPPvPv#",
                b"#vv#vPPvvvvvPPv#vv#",
                b"#v# #vPvvvvvPv# #v#",
                b" #  #v#v###v#v#  #",
                b"     #       #",
            ],
        ),
        (
            4,
            &[
                b"   ####     ####",
                b"  #dppv#####vppd#",
                b" #pPPvvvHHHvvvPPp#",
                b"#pPvPPvvvvvvvPPvPp#",
                b"#vPvPPPvvvvvPPPvPv#",
                b"#vv#vPPvvvvvPPv#vv#",
                b"#v# #vPvvvvvPv# #v#",
                b" #  #v#v###v#v#  #",
                b"     #       #",
            ],
        ),
        (
            7,
            &[
                b"    ##### #####",
                b"   #dpppv#vpppd#",
                b"  #pPPvvv#vvvPPp#",
                b" #pvvPPvvvvvPPvvp#",
                b"#pvPvPPvvvvvPPvPvp#",
                b"#vv#vPvv###vvPv#vv#",
                b"#v# #Pv#   #vP# #v#",
                b" #   #v#   #v#   #",
                b"      #     #",
            ],
        ),
    ],
    (
        1,
        &[
            b"       #     #",
            b"      #p#   #p#",
            b"      #pf# #fp#",
            b"      #pff#ffp#",
            b"      #pdddddp#",
            b"     #pdppppppp#",
            b"     #pp*#pp*#pp#",
            b"     #pp##pp##pp#",
            b"     #pffprrpffp#",
            b"      #ppw##wpp#",
            b"       #pppppp#",
            b"       #vppv#",
            b"       #vvvv#",
            b"        v##v",
            b"        p##p",
        ],
    ),
);

pub(super) static DRAGON: [Sprite; 3] = animate(
    (
        0,
        &[
            b"         #    ##",
            b"         #h#  #y#",
            b"         #yh# #h#",
            b"          #oy#yy#",
            b"          #wwww##",
            b"         #wwuwwww#",
            b"        ##Twwwwww#",
            b" #      #TGwwwwww#",
            b"#y#    #ToTwwwwww##",
            b"#y#    #ywwwwwwwww#",
            b"#w#   ##wwwwwwwwww#",
            b"#w#  #ywwwwwww####",
            b"#kw##ywwwwwyyw#",
            b" #kwwwwwwwykw#",
            b"  #kkyww#wwy#",
            b"    ##kk#wk#",
            b"      ## ##",
        ],
    ),
    [
        (
            0,
            &[
                b"    #",
                b" h #y#",
                b"h*h#hy#",
                b" h#ywyy#",
                b"  #ywwyy#",
                b"  #ykywy#",
                b" #ykykyo#",
                b" #y#yyoyo#",
                b"  # #yoyo#",
                b"     #ooo#",
                b"      #y#",
            ],
        ),
        (
            1,
            &[
                b" h",
                b"",
                b"",
                b"    #####",
                b"   #hhhyy#",
                b"  #ywwkyyy#",
                b" #ywywyoyo#",
                b" #y#yyoyoo#",
                b"  # #yyoo#",
                b"     #yy#",
                b"      ##",
            ],
        ),
        (
            8,
            &[
                b"     #####",
                b"    #hhyyy#",
                b"   #yywwyo#",
                b"  #ywykyo#",
                b"  #y#yoyo#",
                b"   # #oo#",
                b"      ##",
            ],
        ),
    ],
    (
        5,
        &[
            b"          #ww*www#",
            b"         #Twwwwww#",
            b"        #Tww*G#ww#",
            b"        #ywwe##ww##",
            b"         #wccwww#k#",
            b"          #wwwwwww#",
            b"          #ww#kkkk#",
            b"           yy####",
        ],
    ),
);

static MUSHROOM: [[u16; 49]; 45] = {
    let mut cap = [[0; 49]; 45];
    paint(
        &mut cap,
        (
            1,
            &[
                b"                   ###########",
                b"                ###RRRRRRRRRRR###",
                b"              ##RFFFwwwwkkRRRRRRR##",
                b"             #RFAAwwwwwwwwkRRRRRRRR#",
                b"           ##FAAwwwwwwwwwwwkRRRRRRRR##",
                b"          #RFAAwwwwwwwwwwwwkRRRRRRRRRR#",
                b"         #FAAFRwwwwwwwwwwwkkRRRRRRRRRRR#",
                b"        #RAFFRRRwwwwwwwwwkkRRRRRRwwwkRRR#",
                b"       #RFFFwwRRRkkkkkkkkkSSRRRRwwwwwkRRR#",
                b"      #RAAFwwRRRRRRkkkkkSSRRRRRwwwwwwwkRRR#",
                b"     #RFFFRRRRRRRRRRRRRRRRRRRRRwwwwwwwkRRRR#",
                b"     #RFFRRRRRRRRRRRRRRRRRRRRRRRwwwwwkkRRRS#",
                b"    #RFFRRRwwwkkRRFFRRRRRRRRRRRRRkkkkSSRRRSS#",
                b"   #FFRRRwwwwwwwkFFRRRRRRRRRRRRRRRRRRSSRRRSSS#",
                b"   #RRRRwwwwwwwwwkRRRRRRRRwwwkRRRRRRRRRRRRRSS#",
                b"  #FARRRwwwwwwwwwkRRRRRRRwwwwwkRRRRRRRRRRRRRSS#",
                b"  #FRRRRwwwwwwwwkkRRRRRRRwwwwwkRRRRRRRRRwwwRSS#",
                b" #RFRRRRRwwwwwwkkRRRRRRRRRkkkkSSRRRRRRRwwwwkRSS#",
                b" #FRRRRRRRkkkkkkRRRRRRRRRRRRRSSSRRRRRRRwwwwkRSS#",
                b" #SRRRRRRRRSSSSRRRRRRRRRRRRRRRRRRRRRRRRRkkkRRSS#",
                b" #SSRRRRRRRRRRRRRRSQQQQQQQQQQQSRSRRRRRRRRRRSSSS#",
                b" #SSSSRRRRRSSQQQQQALLLLtttttLLAQQQQQSSRRRRSSSSS#",
                b"  #SSSSSQAQALQLtttLLLLLLLLLLLLLtQLtQAQQQQSSSSS#",
                b"   #SSQQALAtQALtQLLkkkkkkkkLLLtQLtQAQttLAQQSS#",
                b"    ##QALttQtLtQLLLLLkkkkkkLLkLLtQtQtttLLAQ##",
                b"      ##QQtttLLL#kkwkkkkkkkkkkL#LLLtttQQ##",
                b"        ####QQQQ#kkkkwwwwwkkkkL#QQQQ####",
                b"            ####kkkwwwwwwwwwkkkL####",
                b"               #kwwwwwwwwwwwwkkL#",
                b"               #kwwwwwwwwwwwwkkL#",
                b"              #kkwwwwwwwwwwwwwkkL#",
                b"              #kwwwwwwwwwwwwwwkkL#",
                b"              #kwwwwwwwwwwwwwkkkL#",
                b"       #      #kwwwwwwwwwwwwkkkkL#     #",
                b"       #n#   #kkwwwwwwwwwwwwwkLkLL#   #n#",
                b"     # #gn#  #kkwwwwwwwwwwwwwwkkLL# #ng# #",
                b"     #n#gnn#w#kkwkwwwkwwwwwwwkkkLL##ngg##n#",
                b"      #nggnwywkkkwwwwwwwwwwwkkkkLL#hggnng#",
                b"       #ggggw##kkkkkwwwwwkkkkkkLL#hyhggg#",
                b"     ###eggggn##kkkkkkkkkkkkkkLL#gghgge###",
                b"      #nggneeggg###LLLLLLLLLL###gggeeggn#",
                b"       ###eeeeeeee############eeeeeeee###",
                b"          ############################",
            ],
        ),
    );
    cap
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_friend_has_three_distinct_poses() {
        for friend in FRIENDS {
            let frames = friend.poses;
            for i in 0..3 {
                assert_ne!(frames[i], frames[(i + 1) % 3]);
            }
        }
    }

    #[test]
    fn flight_is_mirrored_inside_the_repaint_area() {
        const SIDE: usize = 65;
        const MID: usize = SIDE / 2;
        let mut right = [0; SIDE * SIDE];
        let mut left = [0; SIDE * SIDE];
        for (id, friend) in FRIENDS.iter().enumerate() {
            for scale in 1..=3 {
                for ms in [0, friend.beat_ms, friend.beat_ms * 2] {
                    right.fill(0);
                    left.fill(0);
                    draw(
                        &mut Framebuffer::new(SIDE, SIDE, &mut right).unwrap(),
                        id,
                        (MID, MID),
                        ms,
                        scale,
                        false,
                    );
                    draw(
                        &mut Framebuffer::new(SIDE, SIDE, &mut left).unwrap(),
                        id,
                        (MID, MID),
                        ms,
                        scale,
                        true,
                    );
                    let mut ink = 0;
                    for (i, &color) in right.iter().enumerate() {
                        let (x, y) = (i % SIDE, i / SIDE);
                        let axis = 2 * MID - usize::from(scale == 2);
                        if x <= axis {
                            assert_eq!(color, left[y * SIDE + axis - x]);
                        }
                        if color != 0 {
                            assert!(x.abs_diff(MID) <= 10 * scale && y.abs_diff(MID) <= 10 * scale);
                            ink += 1;
                        }
                    }
                    assert!(ink > 40 * scale * scale && ink < 250 * scale * scale);
                }
            }
        }
    }

    #[test]
    fn the_mushroom_fits_the_clearing_and_keeps_its_corners_transparent() {
        let mut pixels = [0; 53 * 53];
        let mut fb = Framebuffer::new(53, 53, &mut pixels).unwrap();
        mushroom(&mut fb, (26, 26));
        assert_ne!(fb.get(26, 26), Some(Rgb565(0)));
        assert_eq!(fb.get(2, 4), Some(Rgb565(0)));
        for (i, &c) in pixels.iter().enumerate() {
            if c != 0 {
                assert!((i % 53).abs_diff(26) <= 24 && (i / 53).abs_diff(26) <= 22);
            }
        }
    }
}
