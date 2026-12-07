//@ rustfmt-config: structural_formatting.toml
// A line comment in an attribute ends its line, and the attribute is formatted around it.
//
#[ derive(
	Debug, // why
	Clone,
) ]
//
struct S;


fn main()
{
	println!( "{:?}", S.clone() );
}


#[ cfg(all
(
	feature = "x", // only with x
	not(target_os = "linux"),
))]
//
fn a() {}


#[ derive( Debug, /* why */ Clone ) ]
//
struct B;


#[ derive( Debug, Clone ) ] // trailing
struct C;


#[ derive(
	// leading
	Debug,
	Clone, // last
) ]
//
struct D;
