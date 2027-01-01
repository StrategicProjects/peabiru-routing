//! The numbers the matching of traces goes by, chosen by giving back the
//! lines of car itineraries, as they are and with noise of 5 to 20 metres
//! and points 10 metres to 5 kilometres apart, on the São Paulo sample and
//! on Helsinki.

/// The least accuracy, metres. Coordinates are kept to a centimetre; with much
/// less than that the cost of a place is no longer a number.
pub(super) const LEAST_ACCURACY_M: f64 = 0.01;

/// The points that vote are this many times the accuracy apart. More loses
/// short streets of lines without noise, fewer makes noise look like a drive.
pub(super) const VOTERS_APART: f64 = 2.0;
/// The places of a point looked at, at most: the nearest.
pub(super) const MOST_PLACES: usize = 16;
/// Two places of a street for one point are this many times the accuracy
/// apart along it.
pub(super) const PLACES_APART: f64 = 4.0;
/// A car may seem to go back by this many times the accuracy, from the
/// farthest it has been. With 3, noise as large as the accuracy breaks a
/// trace now and then.
pub(super) const BACKWARDS: f64 = 5.0;

/// The scale of the difference between the metres driven and the straight
/// line: this many times the accuracy, and this part of the straight line.
/// More of the straight line suits points far apart, less those with noise,
/// which then put fewer loops in the drive.
pub(super) const SCALE_ACCURACY: f64 = 1.0;
pub(super) const SCALE_STRAIGHT: f64 = 0.3;
/// How much of what the points between two voters add to the straight line
/// counts as a difference, for a drive as long as the line through them.
/// With less, noise passes for loops; without this, one line in twenty of a
/// city does not give its short side streets back.
pub(super) const ALONG: f64 = 0.5;
/// What turning round at a junction costs. With 3, noise makes a car turn
/// round in side streets; 20 is no better.
pub(super) const TURNING_ROUND: f64 = 10.0;

/// The longest way between two points: this many times the straight line
/// and this many metres, and never more than so many.
pub(super) const LONGEST_TIMES: f64 = 5.0;
pub(super) const LONGEST_MORE_M: f64 = 100.0;
pub(super) const LONGEST_M: f64 = 200_000.0;
/// Points farther apart than this are looked for with an estimate of the
/// time left, metres.
pub(super) const FAR_M: f64 = 1000.0;

/// A street at an end of a drive that the car is on for less than this is
/// left out, millimetres.
pub(super) const TOUCH_MM: i32 = 1000;
/// Points that go this many times the accuracy away, or more, while the car
/// drives less than half as much, do not follow the street: they cross it, or
/// go against the only way of it.
pub(super) const CROSSING: f64 = 2.0;
/// A point between two voters is on the part of the drive between them,
/// unless the way just before or after is nearer by more than this, metres.
pub(super) const ASIDE_M: f64 = 1.0;
