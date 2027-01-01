//! The angles and lengths that decide what is a maneuver, all in one place.
//! Angles are whole degrees away from straight on, lengths millimetres;
//! every limit is inclusive unless it says otherwise.

/// Up to this angle a turn is `straight`; up to the next ones `slight`,
/// plain (`left`, `right`) and `sharp`; beyond the last a `uturn`.
pub(super) const STRAIGHT_MAX: i32 = 20;
pub(super) const SLIGHT_MAX: i32 = 40;
pub(super) const PLAIN_MAX: i32 = 120;
pub(super) const SHARP_MAX: i32 = 170;
/// Turns to one side made together are a `uturn` up to this angle, past the
/// way back (180): the two lanes of a street may come together at an angle.
/// Farther round the car does not go back: each turn is told.
pub(super) const UTURN_MAX: i32 = 230;

/// A street goes straight on, as the obvious way, up to this angle.
pub(super) const OBVIOUS_MAX: i32 = 25;
/// Another street of the same priority less than this away from the
/// obvious way makes it not obvious.
pub(super) const OBVIOUS_GAP: i32 = 35;

/// The ways of a fork, and what counts as a way on at the end of a road,
/// are up to this angle.
pub(super) const AHEAD_MAX: i32 = 45;

/// A ramp or a road joins the road it runs into up to this angle; beyond it
/// its end is a turn.
pub(super) const MERGE_MAX: i32 = 50;

/// A new name is told when its street is followed at least this far.
pub(super) const NEW_NAME_MIN_MM: i64 = 200_000;

/// Nothing is told at a junction less than this along the path from where it
/// starts or ends: the car is there already, or arrives there.
pub(super) const AT_END_MM: i64 = 1_000;

/// A slip lane is shorter than this.
pub(super) const SLIP_LANE_MM: i64 = 60_000;
/// A turn at the end of a slip lane, to the side of the lane, is part of it
/// up to this angle where a car could also go another way.
pub(super) const SLIP_LANE_END_MAX: i32 = 50;

/// Two turns less than this apart are one junction.
pub(super) const ONE_JUNCTION_MM: i64 = 30_000;
/// Two turns to opposite sides that add up to no more than this go
/// straight on.
pub(super) const STAGGERED_MAX: i32 = OBVIOUS_MAX;
/// Two turns to the same side that add up to an angle in this range are
/// one turn (a divided road crossed, or entered by its far side).
pub(super) const DIVIDED_MIN: i32 = 60;
pub(super) const DIVIDED_MAX: i32 = 120;
