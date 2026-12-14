// Generated from fixtures/jni/jni.h by `python3 scripts/jni-table.py --emit`; do not edit by hand.
//
// One function per index, so a native that calls an entry this environment does not answer is told which
// entry it called (docs/DECISIONS.md entry 365). The names come from the pinned header, not from memory.

use core::ffi::c_void;

/// Print the entry a native called and end the process. The alternative is a value nobody computed.
pub(crate) fn refuse_named(index: usize, name: &str) -> ! {
    super::note(index);
    super::print_trace(&format!("the guest stopped at entry {index} ({name})"));
    eprintln!(
        "jni: a native called JNI entry {index} ({name}), which this environment does not answer; it refuses \
rather than answer with a guess, and AA_JNI_TRACE prints which entries it did call"
    );
    std::process::abort()
}

unsafe extern "C" fn refuse_0(_env: *mut c_void) -> ! {
    refuse_named(0, "reserved0")
}

unsafe extern "C" fn refuse_1(_env: *mut c_void) -> ! {
    refuse_named(1, "reserved1")
}

unsafe extern "C" fn refuse_2(_env: *mut c_void) -> ! {
    refuse_named(2, "reserved2")
}

unsafe extern "C" fn refuse_3(_env: *mut c_void) -> ! {
    refuse_named(3, "reserved3")
}

unsafe extern "C" fn refuse_4(_env: *mut c_void) -> ! {
    refuse_named(4, "GetVersion")
}

unsafe extern "C" fn refuse_5(_env: *mut c_void) -> ! {
    refuse_named(5, "DefineClass")
}

unsafe extern "C" fn refuse_6(_env: *mut c_void) -> ! {
    refuse_named(6, "FindClass")
}

unsafe extern "C" fn refuse_7(_env: *mut c_void) -> ! {
    refuse_named(7, "FromReflectedMethod")
}

unsafe extern "C" fn refuse_8(_env: *mut c_void) -> ! {
    refuse_named(8, "FromReflectedField")
}

unsafe extern "C" fn refuse_9(_env: *mut c_void) -> ! {
    refuse_named(9, "ToReflectedMethod")
}

unsafe extern "C" fn refuse_10(_env: *mut c_void) -> ! {
    refuse_named(10, "GetSuperclass")
}

unsafe extern "C" fn refuse_11(_env: *mut c_void) -> ! {
    refuse_named(11, "IsAssignableFrom")
}

unsafe extern "C" fn refuse_12(_env: *mut c_void) -> ! {
    refuse_named(12, "ToReflectedField")
}

unsafe extern "C" fn refuse_13(_env: *mut c_void) -> ! {
    refuse_named(13, "Throw")
}

unsafe extern "C" fn refuse_14(_env: *mut c_void) -> ! {
    refuse_named(14, "ThrowNew")
}

unsafe extern "C" fn refuse_15(_env: *mut c_void) -> ! {
    refuse_named(15, "ExceptionOccurred")
}

unsafe extern "C" fn refuse_16(_env: *mut c_void) -> ! {
    refuse_named(16, "ExceptionDescribe")
}

unsafe extern "C" fn refuse_17(_env: *mut c_void) -> ! {
    refuse_named(17, "ExceptionClear")
}

unsafe extern "C" fn refuse_18(_env: *mut c_void) -> ! {
    refuse_named(18, "FatalError")
}

unsafe extern "C" fn refuse_19(_env: *mut c_void) -> ! {
    refuse_named(19, "PushLocalFrame")
}

unsafe extern "C" fn refuse_20(_env: *mut c_void) -> ! {
    refuse_named(20, "PopLocalFrame")
}

unsafe extern "C" fn refuse_21(_env: *mut c_void) -> ! {
    refuse_named(21, "NewGlobalRef")
}

unsafe extern "C" fn refuse_22(_env: *mut c_void) -> ! {
    refuse_named(22, "DeleteGlobalRef")
}

unsafe extern "C" fn refuse_23(_env: *mut c_void) -> ! {
    refuse_named(23, "DeleteLocalRef")
}

unsafe extern "C" fn refuse_24(_env: *mut c_void) -> ! {
    refuse_named(24, "IsSameObject")
}

unsafe extern "C" fn refuse_25(_env: *mut c_void) -> ! {
    refuse_named(25, "NewLocalRef")
}

unsafe extern "C" fn refuse_26(_env: *mut c_void) -> ! {
    refuse_named(26, "EnsureLocalCapacity")
}

unsafe extern "C" fn refuse_27(_env: *mut c_void) -> ! {
    refuse_named(27, "AllocObject")
}

unsafe extern "C" fn refuse_28(_env: *mut c_void) -> ! {
    refuse_named(28, "NewObject")
}

unsafe extern "C" fn refuse_29(_env: *mut c_void) -> ! {
    refuse_named(29, "NewObjectV")
}

unsafe extern "C" fn refuse_30(_env: *mut c_void) -> ! {
    refuse_named(30, "NewObjectA")
}

unsafe extern "C" fn refuse_31(_env: *mut c_void) -> ! {
    refuse_named(31, "GetObjectClass")
}

unsafe extern "C" fn refuse_32(_env: *mut c_void) -> ! {
    refuse_named(32, "IsInstanceOf")
}

unsafe extern "C" fn refuse_33(_env: *mut c_void) -> ! {
    refuse_named(33, "GetMethodID")
}

unsafe extern "C" fn refuse_34(_env: *mut c_void) -> ! {
    refuse_named(34, "CallObjectMethod")
}

unsafe extern "C" fn refuse_35(_env: *mut c_void) -> ! {
    refuse_named(35, "CallObjectMethodV")
}

unsafe extern "C" fn refuse_36(_env: *mut c_void) -> ! {
    refuse_named(36, "CallObjectMethodA")
}

unsafe extern "C" fn refuse_37(_env: *mut c_void) -> ! {
    refuse_named(37, "CallBooleanMethod")
}

unsafe extern "C" fn refuse_38(_env: *mut c_void) -> ! {
    refuse_named(38, "CallBooleanMethodV")
}

unsafe extern "C" fn refuse_39(_env: *mut c_void) -> ! {
    refuse_named(39, "CallBooleanMethodA")
}

unsafe extern "C" fn refuse_40(_env: *mut c_void) -> ! {
    refuse_named(40, "CallByteMethod")
}

unsafe extern "C" fn refuse_41(_env: *mut c_void) -> ! {
    refuse_named(41, "CallByteMethodV")
}

unsafe extern "C" fn refuse_42(_env: *mut c_void) -> ! {
    refuse_named(42, "CallByteMethodA")
}

unsafe extern "C" fn refuse_43(_env: *mut c_void) -> ! {
    refuse_named(43, "CallCharMethod")
}

unsafe extern "C" fn refuse_44(_env: *mut c_void) -> ! {
    refuse_named(44, "CallCharMethodV")
}

unsafe extern "C" fn refuse_45(_env: *mut c_void) -> ! {
    refuse_named(45, "CallCharMethodA")
}

unsafe extern "C" fn refuse_46(_env: *mut c_void) -> ! {
    refuse_named(46, "CallShortMethod")
}

unsafe extern "C" fn refuse_47(_env: *mut c_void) -> ! {
    refuse_named(47, "CallShortMethodV")
}

unsafe extern "C" fn refuse_48(_env: *mut c_void) -> ! {
    refuse_named(48, "CallShortMethodA")
}

unsafe extern "C" fn refuse_49(_env: *mut c_void) -> ! {
    refuse_named(49, "CallIntMethod")
}

unsafe extern "C" fn refuse_50(_env: *mut c_void) -> ! {
    refuse_named(50, "CallIntMethodV")
}

unsafe extern "C" fn refuse_51(_env: *mut c_void) -> ! {
    refuse_named(51, "CallIntMethodA")
}

unsafe extern "C" fn refuse_52(_env: *mut c_void) -> ! {
    refuse_named(52, "CallLongMethod")
}

unsafe extern "C" fn refuse_53(_env: *mut c_void) -> ! {
    refuse_named(53, "CallLongMethodV")
}

unsafe extern "C" fn refuse_54(_env: *mut c_void) -> ! {
    refuse_named(54, "CallLongMethodA")
}

unsafe extern "C" fn refuse_55(_env: *mut c_void) -> ! {
    refuse_named(55, "CallFloatMethod")
}

unsafe extern "C" fn refuse_56(_env: *mut c_void) -> ! {
    refuse_named(56, "CallFloatMethodV")
}

unsafe extern "C" fn refuse_57(_env: *mut c_void) -> ! {
    refuse_named(57, "CallFloatMethodA")
}

unsafe extern "C" fn refuse_58(_env: *mut c_void) -> ! {
    refuse_named(58, "CallDoubleMethod")
}

unsafe extern "C" fn refuse_59(_env: *mut c_void) -> ! {
    refuse_named(59, "CallDoubleMethodV")
}

unsafe extern "C" fn refuse_60(_env: *mut c_void) -> ! {
    refuse_named(60, "CallDoubleMethodA")
}

unsafe extern "C" fn refuse_61(_env: *mut c_void) -> ! {
    refuse_named(61, "CallVoidMethod")
}

unsafe extern "C" fn refuse_62(_env: *mut c_void) -> ! {
    refuse_named(62, "CallVoidMethodV")
}

unsafe extern "C" fn refuse_63(_env: *mut c_void) -> ! {
    refuse_named(63, "CallVoidMethodA")
}

unsafe extern "C" fn refuse_64(_env: *mut c_void) -> ! {
    refuse_named(64, "CallNonvirtualObjectMethod")
}

unsafe extern "C" fn refuse_65(_env: *mut c_void) -> ! {
    refuse_named(65, "CallNonvirtualObjectMethodV")
}

unsafe extern "C" fn refuse_66(_env: *mut c_void) -> ! {
    refuse_named(66, "CallNonvirtualObjectMethodA")
}

unsafe extern "C" fn refuse_67(_env: *mut c_void) -> ! {
    refuse_named(67, "CallNonvirtualBooleanMethod")
}

unsafe extern "C" fn refuse_68(_env: *mut c_void) -> ! {
    refuse_named(68, "CallNonvirtualBooleanMethodV")
}

unsafe extern "C" fn refuse_69(_env: *mut c_void) -> ! {
    refuse_named(69, "CallNonvirtualBooleanMethodA")
}

unsafe extern "C" fn refuse_70(_env: *mut c_void) -> ! {
    refuse_named(70, "CallNonvirtualByteMethod")
}

unsafe extern "C" fn refuse_71(_env: *mut c_void) -> ! {
    refuse_named(71, "CallNonvirtualByteMethodV")
}

unsafe extern "C" fn refuse_72(_env: *mut c_void) -> ! {
    refuse_named(72, "CallNonvirtualByteMethodA")
}

unsafe extern "C" fn refuse_73(_env: *mut c_void) -> ! {
    refuse_named(73, "CallNonvirtualCharMethod")
}

unsafe extern "C" fn refuse_74(_env: *mut c_void) -> ! {
    refuse_named(74, "CallNonvirtualCharMethodV")
}

unsafe extern "C" fn refuse_75(_env: *mut c_void) -> ! {
    refuse_named(75, "CallNonvirtualCharMethodA")
}

unsafe extern "C" fn refuse_76(_env: *mut c_void) -> ! {
    refuse_named(76, "CallNonvirtualShortMethod")
}

unsafe extern "C" fn refuse_77(_env: *mut c_void) -> ! {
    refuse_named(77, "CallNonvirtualShortMethodV")
}

unsafe extern "C" fn refuse_78(_env: *mut c_void) -> ! {
    refuse_named(78, "CallNonvirtualShortMethodA")
}

unsafe extern "C" fn refuse_79(_env: *mut c_void) -> ! {
    refuse_named(79, "CallNonvirtualIntMethod")
}

unsafe extern "C" fn refuse_80(_env: *mut c_void) -> ! {
    refuse_named(80, "CallNonvirtualIntMethodV")
}

unsafe extern "C" fn refuse_81(_env: *mut c_void) -> ! {
    refuse_named(81, "CallNonvirtualIntMethodA")
}

unsafe extern "C" fn refuse_82(_env: *mut c_void) -> ! {
    refuse_named(82, "CallNonvirtualLongMethod")
}

unsafe extern "C" fn refuse_83(_env: *mut c_void) -> ! {
    refuse_named(83, "CallNonvirtualLongMethodV")
}

unsafe extern "C" fn refuse_84(_env: *mut c_void) -> ! {
    refuse_named(84, "CallNonvirtualLongMethodA")
}

unsafe extern "C" fn refuse_85(_env: *mut c_void) -> ! {
    refuse_named(85, "CallNonvirtualFloatMethod")
}

unsafe extern "C" fn refuse_86(_env: *mut c_void) -> ! {
    refuse_named(86, "CallNonvirtualFloatMethodV")
}

unsafe extern "C" fn refuse_87(_env: *mut c_void) -> ! {
    refuse_named(87, "CallNonvirtualFloatMethodA")
}

unsafe extern "C" fn refuse_88(_env: *mut c_void) -> ! {
    refuse_named(88, "CallNonvirtualDoubleMethod")
}

unsafe extern "C" fn refuse_89(_env: *mut c_void) -> ! {
    refuse_named(89, "CallNonvirtualDoubleMethodV")
}

unsafe extern "C" fn refuse_90(_env: *mut c_void) -> ! {
    refuse_named(90, "CallNonvirtualDoubleMethodA")
}

unsafe extern "C" fn refuse_91(_env: *mut c_void) -> ! {
    refuse_named(91, "CallNonvirtualVoidMethod")
}

unsafe extern "C" fn refuse_92(_env: *mut c_void) -> ! {
    refuse_named(92, "CallNonvirtualVoidMethodV")
}

unsafe extern "C" fn refuse_93(_env: *mut c_void) -> ! {
    refuse_named(93, "CallNonvirtualVoidMethodA")
}

unsafe extern "C" fn refuse_94(_env: *mut c_void) -> ! {
    refuse_named(94, "GetFieldID")
}

unsafe extern "C" fn refuse_95(_env: *mut c_void) -> ! {
    refuse_named(95, "GetObjectField")
}

unsafe extern "C" fn refuse_96(_env: *mut c_void) -> ! {
    refuse_named(96, "GetBooleanField")
}

unsafe extern "C" fn refuse_97(_env: *mut c_void) -> ! {
    refuse_named(97, "GetByteField")
}

unsafe extern "C" fn refuse_98(_env: *mut c_void) -> ! {
    refuse_named(98, "GetCharField")
}

unsafe extern "C" fn refuse_99(_env: *mut c_void) -> ! {
    refuse_named(99, "GetShortField")
}

unsafe extern "C" fn refuse_100(_env: *mut c_void) -> ! {
    refuse_named(100, "GetIntField")
}

unsafe extern "C" fn refuse_101(_env: *mut c_void) -> ! {
    refuse_named(101, "GetLongField")
}

unsafe extern "C" fn refuse_102(_env: *mut c_void) -> ! {
    refuse_named(102, "GetFloatField")
}

unsafe extern "C" fn refuse_103(_env: *mut c_void) -> ! {
    refuse_named(103, "GetDoubleField")
}

unsafe extern "C" fn refuse_104(_env: *mut c_void) -> ! {
    refuse_named(104, "SetObjectField")
}

unsafe extern "C" fn refuse_105(_env: *mut c_void) -> ! {
    refuse_named(105, "SetBooleanField")
}

unsafe extern "C" fn refuse_106(_env: *mut c_void) -> ! {
    refuse_named(106, "SetByteField")
}

unsafe extern "C" fn refuse_107(_env: *mut c_void) -> ! {
    refuse_named(107, "SetCharField")
}

unsafe extern "C" fn refuse_108(_env: *mut c_void) -> ! {
    refuse_named(108, "SetShortField")
}

unsafe extern "C" fn refuse_109(_env: *mut c_void) -> ! {
    refuse_named(109, "SetIntField")
}

unsafe extern "C" fn refuse_110(_env: *mut c_void) -> ! {
    refuse_named(110, "SetLongField")
}

unsafe extern "C" fn refuse_111(_env: *mut c_void) -> ! {
    refuse_named(111, "SetFloatField")
}

unsafe extern "C" fn refuse_112(_env: *mut c_void) -> ! {
    refuse_named(112, "SetDoubleField")
}

unsafe extern "C" fn refuse_113(_env: *mut c_void) -> ! {
    refuse_named(113, "GetStaticMethodID")
}

unsafe extern "C" fn refuse_114(_env: *mut c_void) -> ! {
    refuse_named(114, "CallStaticObjectMethod")
}

unsafe extern "C" fn refuse_115(_env: *mut c_void) -> ! {
    refuse_named(115, "CallStaticObjectMethodV")
}

unsafe extern "C" fn refuse_116(_env: *mut c_void) -> ! {
    refuse_named(116, "CallStaticObjectMethodA")
}

unsafe extern "C" fn refuse_117(_env: *mut c_void) -> ! {
    refuse_named(117, "CallStaticBooleanMethod")
}

unsafe extern "C" fn refuse_118(_env: *mut c_void) -> ! {
    refuse_named(118, "CallStaticBooleanMethodV")
}

unsafe extern "C" fn refuse_119(_env: *mut c_void) -> ! {
    refuse_named(119, "CallStaticBooleanMethodA")
}

unsafe extern "C" fn refuse_120(_env: *mut c_void) -> ! {
    refuse_named(120, "CallStaticByteMethod")
}

unsafe extern "C" fn refuse_121(_env: *mut c_void) -> ! {
    refuse_named(121, "CallStaticByteMethodV")
}

unsafe extern "C" fn refuse_122(_env: *mut c_void) -> ! {
    refuse_named(122, "CallStaticByteMethodA")
}

unsafe extern "C" fn refuse_123(_env: *mut c_void) -> ! {
    refuse_named(123, "CallStaticCharMethod")
}

unsafe extern "C" fn refuse_124(_env: *mut c_void) -> ! {
    refuse_named(124, "CallStaticCharMethodV")
}

unsafe extern "C" fn refuse_125(_env: *mut c_void) -> ! {
    refuse_named(125, "CallStaticCharMethodA")
}

unsafe extern "C" fn refuse_126(_env: *mut c_void) -> ! {
    refuse_named(126, "CallStaticShortMethod")
}

unsafe extern "C" fn refuse_127(_env: *mut c_void) -> ! {
    refuse_named(127, "CallStaticShortMethodV")
}

unsafe extern "C" fn refuse_128(_env: *mut c_void) -> ! {
    refuse_named(128, "CallStaticShortMethodA")
}

unsafe extern "C" fn refuse_129(_env: *mut c_void) -> ! {
    refuse_named(129, "CallStaticIntMethod")
}

unsafe extern "C" fn refuse_130(_env: *mut c_void) -> ! {
    refuse_named(130, "CallStaticIntMethodV")
}

unsafe extern "C" fn refuse_131(_env: *mut c_void) -> ! {
    refuse_named(131, "CallStaticIntMethodA")
}

unsafe extern "C" fn refuse_132(_env: *mut c_void) -> ! {
    refuse_named(132, "CallStaticLongMethod")
}

unsafe extern "C" fn refuse_133(_env: *mut c_void) -> ! {
    refuse_named(133, "CallStaticLongMethodV")
}

unsafe extern "C" fn refuse_134(_env: *mut c_void) -> ! {
    refuse_named(134, "CallStaticLongMethodA")
}

unsafe extern "C" fn refuse_135(_env: *mut c_void) -> ! {
    refuse_named(135, "CallStaticFloatMethod")
}

unsafe extern "C" fn refuse_136(_env: *mut c_void) -> ! {
    refuse_named(136, "CallStaticFloatMethodV")
}

unsafe extern "C" fn refuse_137(_env: *mut c_void) -> ! {
    refuse_named(137, "CallStaticFloatMethodA")
}

unsafe extern "C" fn refuse_138(_env: *mut c_void) -> ! {
    refuse_named(138, "CallStaticDoubleMethod")
}

unsafe extern "C" fn refuse_139(_env: *mut c_void) -> ! {
    refuse_named(139, "CallStaticDoubleMethodV")
}

unsafe extern "C" fn refuse_140(_env: *mut c_void) -> ! {
    refuse_named(140, "CallStaticDoubleMethodA")
}

unsafe extern "C" fn refuse_141(_env: *mut c_void) -> ! {
    refuse_named(141, "CallStaticVoidMethod")
}

unsafe extern "C" fn refuse_142(_env: *mut c_void) -> ! {
    refuse_named(142, "CallStaticVoidMethodV")
}

unsafe extern "C" fn refuse_143(_env: *mut c_void) -> ! {
    refuse_named(143, "CallStaticVoidMethodA")
}

unsafe extern "C" fn refuse_144(_env: *mut c_void) -> ! {
    refuse_named(144, "GetStaticFieldID")
}

unsafe extern "C" fn refuse_145(_env: *mut c_void) -> ! {
    refuse_named(145, "GetStaticObjectField")
}

unsafe extern "C" fn refuse_146(_env: *mut c_void) -> ! {
    refuse_named(146, "GetStaticBooleanField")
}

unsafe extern "C" fn refuse_147(_env: *mut c_void) -> ! {
    refuse_named(147, "GetStaticByteField")
}

unsafe extern "C" fn refuse_148(_env: *mut c_void) -> ! {
    refuse_named(148, "GetStaticCharField")
}

unsafe extern "C" fn refuse_149(_env: *mut c_void) -> ! {
    refuse_named(149, "GetStaticShortField")
}

unsafe extern "C" fn refuse_150(_env: *mut c_void) -> ! {
    refuse_named(150, "GetStaticIntField")
}

unsafe extern "C" fn refuse_151(_env: *mut c_void) -> ! {
    refuse_named(151, "GetStaticLongField")
}

unsafe extern "C" fn refuse_152(_env: *mut c_void) -> ! {
    refuse_named(152, "GetStaticFloatField")
}

unsafe extern "C" fn refuse_153(_env: *mut c_void) -> ! {
    refuse_named(153, "GetStaticDoubleField")
}

unsafe extern "C" fn refuse_154(_env: *mut c_void) -> ! {
    refuse_named(154, "SetStaticObjectField")
}

unsafe extern "C" fn refuse_155(_env: *mut c_void) -> ! {
    refuse_named(155, "SetStaticBooleanField")
}

unsafe extern "C" fn refuse_156(_env: *mut c_void) -> ! {
    refuse_named(156, "SetStaticByteField")
}

unsafe extern "C" fn refuse_157(_env: *mut c_void) -> ! {
    refuse_named(157, "SetStaticCharField")
}

unsafe extern "C" fn refuse_158(_env: *mut c_void) -> ! {
    refuse_named(158, "SetStaticShortField")
}

unsafe extern "C" fn refuse_159(_env: *mut c_void) -> ! {
    refuse_named(159, "SetStaticIntField")
}

unsafe extern "C" fn refuse_160(_env: *mut c_void) -> ! {
    refuse_named(160, "SetStaticLongField")
}

unsafe extern "C" fn refuse_161(_env: *mut c_void) -> ! {
    refuse_named(161, "SetStaticFloatField")
}

unsafe extern "C" fn refuse_162(_env: *mut c_void) -> ! {
    refuse_named(162, "SetStaticDoubleField")
}

unsafe extern "C" fn refuse_163(_env: *mut c_void) -> ! {
    refuse_named(163, "NewString")
}

unsafe extern "C" fn refuse_164(_env: *mut c_void) -> ! {
    refuse_named(164, "GetStringLength")
}

unsafe extern "C" fn refuse_165(_env: *mut c_void) -> ! {
    refuse_named(165, "GetStringChars")
}

unsafe extern "C" fn refuse_166(_env: *mut c_void) -> ! {
    refuse_named(166, "ReleaseStringChars")
}

unsafe extern "C" fn refuse_167(_env: *mut c_void) -> ! {
    refuse_named(167, "NewStringUTF")
}

unsafe extern "C" fn refuse_168(_env: *mut c_void) -> ! {
    refuse_named(168, "GetStringUTFLength")
}

unsafe extern "C" fn refuse_169(_env: *mut c_void) -> ! {
    refuse_named(169, "GetStringUTFChars")
}

unsafe extern "C" fn refuse_170(_env: *mut c_void) -> ! {
    refuse_named(170, "ReleaseStringUTFChars")
}

unsafe extern "C" fn refuse_171(_env: *mut c_void) -> ! {
    refuse_named(171, "GetArrayLength")
}

unsafe extern "C" fn refuse_172(_env: *mut c_void) -> ! {
    refuse_named(172, "NewObjectArray")
}

unsafe extern "C" fn refuse_173(_env: *mut c_void) -> ! {
    refuse_named(173, "GetObjectArrayElement")
}

unsafe extern "C" fn refuse_174(_env: *mut c_void) -> ! {
    refuse_named(174, "SetObjectArrayElement")
}

unsafe extern "C" fn refuse_175(_env: *mut c_void) -> ! {
    refuse_named(175, "NewBooleanArray")
}

unsafe extern "C" fn refuse_176(_env: *mut c_void) -> ! {
    refuse_named(176, "NewByteArray")
}

unsafe extern "C" fn refuse_177(_env: *mut c_void) -> ! {
    refuse_named(177, "NewCharArray")
}

unsafe extern "C" fn refuse_178(_env: *mut c_void) -> ! {
    refuse_named(178, "NewShortArray")
}

unsafe extern "C" fn refuse_179(_env: *mut c_void) -> ! {
    refuse_named(179, "NewIntArray")
}

unsafe extern "C" fn refuse_180(_env: *mut c_void) -> ! {
    refuse_named(180, "NewLongArray")
}

unsafe extern "C" fn refuse_181(_env: *mut c_void) -> ! {
    refuse_named(181, "NewFloatArray")
}

unsafe extern "C" fn refuse_182(_env: *mut c_void) -> ! {
    refuse_named(182, "NewDoubleArray")
}

unsafe extern "C" fn refuse_183(_env: *mut c_void) -> ! {
    refuse_named(183, "GetBooleanArrayElements")
}

unsafe extern "C" fn refuse_184(_env: *mut c_void) -> ! {
    refuse_named(184, "GetByteArrayElements")
}

unsafe extern "C" fn refuse_185(_env: *mut c_void) -> ! {
    refuse_named(185, "GetCharArrayElements")
}

unsafe extern "C" fn refuse_186(_env: *mut c_void) -> ! {
    refuse_named(186, "GetShortArrayElements")
}

unsafe extern "C" fn refuse_187(_env: *mut c_void) -> ! {
    refuse_named(187, "GetIntArrayElements")
}

unsafe extern "C" fn refuse_188(_env: *mut c_void) -> ! {
    refuse_named(188, "GetLongArrayElements")
}

unsafe extern "C" fn refuse_189(_env: *mut c_void) -> ! {
    refuse_named(189, "GetFloatArrayElements")
}

unsafe extern "C" fn refuse_190(_env: *mut c_void) -> ! {
    refuse_named(190, "GetDoubleArrayElements")
}

unsafe extern "C" fn refuse_191(_env: *mut c_void) -> ! {
    refuse_named(191, "ReleaseBooleanArrayElements")
}

unsafe extern "C" fn refuse_192(_env: *mut c_void) -> ! {
    refuse_named(192, "ReleaseByteArrayElements")
}

unsafe extern "C" fn refuse_193(_env: *mut c_void) -> ! {
    refuse_named(193, "ReleaseCharArrayElements")
}

unsafe extern "C" fn refuse_194(_env: *mut c_void) -> ! {
    refuse_named(194, "ReleaseShortArrayElements")
}

unsafe extern "C" fn refuse_195(_env: *mut c_void) -> ! {
    refuse_named(195, "ReleaseIntArrayElements")
}

unsafe extern "C" fn refuse_196(_env: *mut c_void) -> ! {
    refuse_named(196, "ReleaseLongArrayElements")
}

unsafe extern "C" fn refuse_197(_env: *mut c_void) -> ! {
    refuse_named(197, "ReleaseFloatArrayElements")
}

unsafe extern "C" fn refuse_198(_env: *mut c_void) -> ! {
    refuse_named(198, "ReleaseDoubleArrayElements")
}

unsafe extern "C" fn refuse_199(_env: *mut c_void) -> ! {
    refuse_named(199, "GetBooleanArrayRegion")
}

unsafe extern "C" fn refuse_200(_env: *mut c_void) -> ! {
    refuse_named(200, "GetByteArrayRegion")
}

unsafe extern "C" fn refuse_201(_env: *mut c_void) -> ! {
    refuse_named(201, "GetCharArrayRegion")
}

unsafe extern "C" fn refuse_202(_env: *mut c_void) -> ! {
    refuse_named(202, "GetShortArrayRegion")
}

unsafe extern "C" fn refuse_203(_env: *mut c_void) -> ! {
    refuse_named(203, "GetIntArrayRegion")
}

unsafe extern "C" fn refuse_204(_env: *mut c_void) -> ! {
    refuse_named(204, "GetLongArrayRegion")
}

unsafe extern "C" fn refuse_205(_env: *mut c_void) -> ! {
    refuse_named(205, "GetFloatArrayRegion")
}

unsafe extern "C" fn refuse_206(_env: *mut c_void) -> ! {
    refuse_named(206, "GetDoubleArrayRegion")
}

unsafe extern "C" fn refuse_207(_env: *mut c_void) -> ! {
    refuse_named(207, "SetBooleanArrayRegion")
}

unsafe extern "C" fn refuse_208(_env: *mut c_void) -> ! {
    refuse_named(208, "SetByteArrayRegion")
}

unsafe extern "C" fn refuse_209(_env: *mut c_void) -> ! {
    refuse_named(209, "SetCharArrayRegion")
}

unsafe extern "C" fn refuse_210(_env: *mut c_void) -> ! {
    refuse_named(210, "SetShortArrayRegion")
}

unsafe extern "C" fn refuse_211(_env: *mut c_void) -> ! {
    refuse_named(211, "SetIntArrayRegion")
}

unsafe extern "C" fn refuse_212(_env: *mut c_void) -> ! {
    refuse_named(212, "SetLongArrayRegion")
}

unsafe extern "C" fn refuse_213(_env: *mut c_void) -> ! {
    refuse_named(213, "SetFloatArrayRegion")
}

unsafe extern "C" fn refuse_214(_env: *mut c_void) -> ! {
    refuse_named(214, "SetDoubleArrayRegion")
}

unsafe extern "C" fn refuse_215(_env: *mut c_void) -> ! {
    refuse_named(215, "RegisterNatives")
}

unsafe extern "C" fn refuse_216(_env: *mut c_void) -> ! {
    refuse_named(216, "UnregisterNatives")
}

unsafe extern "C" fn refuse_217(_env: *mut c_void) -> ! {
    refuse_named(217, "MonitorEnter")
}

unsafe extern "C" fn refuse_218(_env: *mut c_void) -> ! {
    refuse_named(218, "MonitorExit")
}

unsafe extern "C" fn refuse_219(_env: *mut c_void) -> ! {
    refuse_named(219, "GetJavaVM")
}

unsafe extern "C" fn refuse_220(_env: *mut c_void) -> ! {
    refuse_named(220, "GetStringRegion")
}

unsafe extern "C" fn refuse_221(_env: *mut c_void) -> ! {
    refuse_named(221, "GetStringUTFRegion")
}

unsafe extern "C" fn refuse_222(_env: *mut c_void) -> ! {
    refuse_named(222, "GetPrimitiveArrayCritical")
}

unsafe extern "C" fn refuse_223(_env: *mut c_void) -> ! {
    refuse_named(223, "ReleasePrimitiveArrayCritical")
}

unsafe extern "C" fn refuse_224(_env: *mut c_void) -> ! {
    refuse_named(224, "GetStringCritical")
}

unsafe extern "C" fn refuse_225(_env: *mut c_void) -> ! {
    refuse_named(225, "ReleaseStringCritical")
}

unsafe extern "C" fn refuse_226(_env: *mut c_void) -> ! {
    refuse_named(226, "NewWeakGlobalRef")
}

unsafe extern "C" fn refuse_227(_env: *mut c_void) -> ! {
    refuse_named(227, "DeleteWeakGlobalRef")
}

unsafe extern "C" fn refuse_228(_env: *mut c_void) -> ! {
    refuse_named(228, "ExceptionCheck")
}

unsafe extern "C" fn refuse_229(_env: *mut c_void) -> ! {
    refuse_named(229, "NewDirectByteBuffer")
}

unsafe extern "C" fn refuse_230(_env: *mut c_void) -> ! {
    refuse_named(230, "GetDirectBufferAddress")
}

unsafe extern "C" fn refuse_231(_env: *mut c_void) -> ! {
    refuse_named(231, "GetDirectBufferCapacity")
}

unsafe extern "C" fn refuse_232(_env: *mut c_void) -> ! {
    refuse_named(232, "GetObjectRefType")
}

/// The refusal for every index, in the header's order.
pub(crate) static REFUSALS: [unsafe extern "C" fn(*mut c_void) -> !; 233] = [
    refuse_0, refuse_1, refuse_2, refuse_3, refuse_4, refuse_5, refuse_6, refuse_7, refuse_8,
    refuse_9, refuse_10, refuse_11, refuse_12, refuse_13, refuse_14, refuse_15, refuse_16,
    refuse_17, refuse_18, refuse_19, refuse_20, refuse_21, refuse_22, refuse_23, refuse_24,
    refuse_25, refuse_26, refuse_27, refuse_28, refuse_29, refuse_30, refuse_31, refuse_32,
    refuse_33, refuse_34, refuse_35, refuse_36, refuse_37, refuse_38, refuse_39, refuse_40,
    refuse_41, refuse_42, refuse_43, refuse_44, refuse_45, refuse_46, refuse_47, refuse_48,
    refuse_49, refuse_50, refuse_51, refuse_52, refuse_53, refuse_54, refuse_55, refuse_56,
    refuse_57, refuse_58, refuse_59, refuse_60, refuse_61, refuse_62, refuse_63, refuse_64,
    refuse_65, refuse_66, refuse_67, refuse_68, refuse_69, refuse_70, refuse_71, refuse_72,
    refuse_73, refuse_74, refuse_75, refuse_76, refuse_77, refuse_78, refuse_79, refuse_80,
    refuse_81, refuse_82, refuse_83, refuse_84, refuse_85, refuse_86, refuse_87, refuse_88,
    refuse_89, refuse_90, refuse_91, refuse_92, refuse_93, refuse_94, refuse_95, refuse_96,
    refuse_97, refuse_98, refuse_99, refuse_100, refuse_101, refuse_102, refuse_103, refuse_104,
    refuse_105, refuse_106, refuse_107, refuse_108, refuse_109, refuse_110, refuse_111, refuse_112,
    refuse_113, refuse_114, refuse_115, refuse_116, refuse_117, refuse_118, refuse_119, refuse_120,
    refuse_121, refuse_122, refuse_123, refuse_124, refuse_125, refuse_126, refuse_127, refuse_128,
    refuse_129, refuse_130, refuse_131, refuse_132, refuse_133, refuse_134, refuse_135, refuse_136,
    refuse_137, refuse_138, refuse_139, refuse_140, refuse_141, refuse_142, refuse_143, refuse_144,
    refuse_145, refuse_146, refuse_147, refuse_148, refuse_149, refuse_150, refuse_151, refuse_152,
    refuse_153, refuse_154, refuse_155, refuse_156, refuse_157, refuse_158, refuse_159, refuse_160,
    refuse_161, refuse_162, refuse_163, refuse_164, refuse_165, refuse_166, refuse_167, refuse_168,
    refuse_169, refuse_170, refuse_171, refuse_172, refuse_173, refuse_174, refuse_175, refuse_176,
    refuse_177, refuse_178, refuse_179, refuse_180, refuse_181, refuse_182, refuse_183, refuse_184,
    refuse_185, refuse_186, refuse_187, refuse_188, refuse_189, refuse_190, refuse_191, refuse_192,
    refuse_193, refuse_194, refuse_195, refuse_196, refuse_197, refuse_198, refuse_199, refuse_200,
    refuse_201, refuse_202, refuse_203, refuse_204, refuse_205, refuse_206, refuse_207, refuse_208,
    refuse_209, refuse_210, refuse_211, refuse_212, refuse_213, refuse_214, refuse_215, refuse_216,
    refuse_217, refuse_218, refuse_219, refuse_220, refuse_221, refuse_222, refuse_223, refuse_224,
    refuse_225, refuse_226, refuse_227, refuse_228, refuse_229, refuse_230, refuse_231, refuse_232,
];
